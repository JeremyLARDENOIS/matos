# Spec : cache de build par dépôt pour les pods de tâche

Statut : proposée le 2026-12-21. Taille M, une PR.

## Objectif

Un run sur un dépôt Rust (autharie, ferriskey, matos) réutilise les dépendances compilées et les crates téléchargées par les runs précédents du même dépôt, au lieu de tout reconstruire à chaque pod.

## État actuel (vérifié dans le code)

- Le pod de tâche n'a que des `emptyDir` : `/workspace` 4Gi, `/tmp` 1Gi, `/home/executor` 1Gi (`libs/runner-kube/src/manifest.rs:38`).
- `CARGO_TARGET_DIR` est `/workspace/.matos/target` et `CARGO_HOME` est `/home/executor/.cargo` (`deploy/executor/entrypoint.sh:71`). Tout disparaît avec le pod.
- Le worker crée un Job par run et attend que le pod démarre. Un pod bloqué en `Pending` attend jusqu'à `activeDeadlineSeconds` (`libs/runner-kube/src/runner.rs:121`).

## Décisions (question batch du 2026-12-21)

1. Stockage : Longhorn, volumes `ReadWriteMany`.
2. Contenu : le `target/` Rust et le registre cargo (`registry/`, `git/`). Pas de cache npm ni uv.
3. Concurrence : N slots verrouillés par dépôt. Un run prend un slot libre, sinon il build à froid.
4. Écriture : tous les runs du dépôt écrivent dans son cache.

## Conception

- Un PVC par dépôt dans le namespace des tâches, créé à la demande par le worker. Jamais supprimé par Matos.
  - Nom : `matos-cache-<owner>-<name>` réduit au format DNS-1123, suffixé d'un hash stable de `owner/name` en minuscules. 63 caractères au plus.
  - `ReadWriteMany`, `storageClassName` et taille venant de la config.
  - Labels `app.kubernetes.io/part-of=matos`, `matos.dev/cache=build`. Annotation `matos.dev/repository=<owner>/<name>`.
- PVC absent : le worker le crée et attend qu'il soit `Bound` (délai configurable, 60 s par défaut). PVC existant mais pas `Bound` : pas d'attente, sinon un stockage cassé coûterait 60 s à chaque run. Dans ces cas, ou en cas d'erreur Kubernetes, le run part sans cache et un `warn` est journalisé.
- Le pod monte le PVC sur `/cache` et reçoit `MATOS_CACHE_DIR=/cache` et `MATOS_CACHE_SLOTS=<n>`.
- Disposition du volume. Tout ce qui est modifiable vit sous le verrou d'un slot, rien n'est partagé entre deux runs actifs :

  ```
  /cache/slots/<i>.lock
  /cache/slots/<i>/target/
  /cache/slots/<i>/cargo/registry/
  /cache/slots/<i>/cargo/git/
  ```

- `deploy/executor/cache.sh`, appelé par l'entrypoint avant le premier build :
  1. Pas de `MATOS_CACHE_DIR`, ou dossier non inscriptible → cache désactivé, une ligne sur stderr.
  2. Prend le premier slot dont `flock -n` réussit et garde le verrou jusqu'à la fin du pod.
  3. Volume rempli à plus de 80 % → vide le slot choisi avant usage.
  4. `CARGO_TARGET_DIR=/cache/slots/<i>/target`. `$CARGO_HOME/registry` et `$CARGO_HOME/git` deviennent des liens vers le slot. `config.toml` reste local.
  5. Aucun slot libre → comportement actuel, une ligne sur stderr.
- Config worker (chart → worker) : `EXECUTOR_CACHE_STORAGE_CLASS` (vide = cache désactivé), `EXECUTOR_CACHE_SIZE` (30Gi), `EXECUTOR_CACHE_SLOTS` (2), `EXECUTOR_CACHE_BIND_TIMEOUT_SECS` (60).
- RBAC : le Role du worker gagne `persistentvolumeclaims` en `get` et `create` dans le namespace des tâches. Pas `delete`.

## Invariants

1. Le cache ne fait jamais échouer un run. Absent, non lié, non monté en écriture, plein ou occupé : le run part comme aujourd'hui. [test] Limite : un PVC `Bound` que le nœud n'arrive pas à monter bloque le pod en `ContainerCreating` jusqu'à l'échéance du Job (voir Risques).
2. Un pod ne monte que le cache de son propre dépôt. Le nom du PVC est une fonction du `RepositoryRef`, construite par un seul type. [type + test]
3. Deux pods actifs n'écrivent jamais dans le même slot. [verrou `flock`, test shell]
4. Cache désactivé → le Job produit est identique à celui d'aujourd'hui. [test]
5. Le worker ne supprime jamais un PVC de cache. [RBAC sans `delete`]

## Hors périmètre

- Caches npm/pnpm, uv/pip, toolchains rustup.
- Suppression automatique du cache d'un dépôt retiré. Purge manuelle : `kubectl delete pvc -l matos.dev/cache=build`.
- Cache distant de compilation (sccache).
- Détection d'un pod bloqué en `ContainerCreating` avant l'échéance (défaut existant, issue séparée).

## Acceptance

1. Cache configuré : le Job monte le PVC du dépôt sur `/cache` et le pod reçoit `MATOS_CACHE_DIR` et `MATOS_CACHE_SLOTS`.
2. Cache non configuré : le Job ne contient ni volume `cache` ni variable `MATOS_CACHE_*`.
3. Le nom du PVC est valide DNS-1123, fait 63 caractères au plus, ne dépend pas de la casse, et diffère pour deux dépôts différents.
4. Le PVC créé est `ReadWriteMany`, porte la classe, la taille, les labels et l'annotation attendus.
5. PVC `Bound` → cache utilisé. PVC qui reste `Pending` au-delà du délai, ou erreur API → run sans cache.
6. Shell : deux processus concurrents obtiennent deux slots différents.
7. Shell : tous les slots verrouillés → `CARGO_TARGET_DIR` reste local et le script réussit.
8. Shell : volume au-dessus du seuil → le slot choisi est vidé avant usage.
9. Shell : `MATOS_CACHE_DIR` absent ou non inscriptible → script réussi, cache désactivé.
10. Shell : `registry` et `git` de `CARGO_HOME` pointent vers le slot, `config.toml` reste local.
11. Chart : `executor.cache.storageClass` défini → variables `EXECUTOR_CACHE_*` dans la ConfigMap du worker et verbes PVC dans le Role. Non défini → rien de neuf rendu.

## Risques

- Longhorn RWX et `fsGroup` : je n'ai pas vérifié que le dossier racine du volume est inscriptible par l'UID 1000. Couvert par l'invariant 1 (le cache se désactive). À vérifier sur le cluster XO au premier déploiement.
- `flock` sur NFS (Longhorn RWX = NFSv4) : Linux le traduit en verrou POSIX côté serveur, possédé par le fichier ouvert et donc tenu tant que l'entrypoint garde le descripteur. Un nœud qui meurt libère le verrou à l'expiration du bail NFS (~90 s). À vérifier sur le cluster avec deux pods.
- Montage en échec (attach Longhorn, share-manager absent) : le pod reste en `ContainerCreating` jusqu'à `activeDeadlineSeconds`. Le défaut existe déjà pour tout volume, le cache ajoute une cause. Suite : détecter `FailedMount` et relancer le run sans cache (issue séparée).
- Bascule du share-manager Longhorn (drain d'un nœud) : les I/O sur `/cache` se figent le temps de la bascule. Un build en cours peut ralentir ou échouer. Le run suivant repart normalement.

## Modules et fichiers

- `libs/runner-kube` : `cache.rs` (nom du PVC, manifeste, état), `config.rs`, `manifest.rs`, `runner.rs`, `error.rs`, `lib.rs`.
- `libs/args/src/lib.rs`, `apps/worker/src/main.rs`.
- `deploy/executor/cache.sh`, `cache_test.sh`, `entrypoint.sh`.
- `deploy/helm/matos/values.yaml`, `templates/worker/configmap.yaml`, `templates/worker/executor-rbac.yaml`, `README.md`.

## Vérification

- Boucle : `cargo test -p matos-runner-kube`, `bash deploy/executor/cache_test.sh`.
- Sortie : `cargo clippy -p matos-runner-kube -p matos-args -p matos-worker --all-targets -- -D warnings`, `cargo test -p matos-runner-kube -p matos-args`, `for t in deploy/executor/*_test.sh; do bash "$t"; done`, `helm lint deploy/helm/matos`, `helm template` avec et sans `executor.cache.storageClass`.
