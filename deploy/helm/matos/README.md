# Chart Helm Matos

Déploie les composants de Matos : `api` (4100), `mcp-kanban` (4101), `worker` et `exporter` (sans Service) et `console` (nginx, 8080), plus un Job de migrations.

Postgres, Iggy, FerrisKey et le endpoint LLM sont des dépendances externes : le chart ne fait que les référencer par valeurs.

## Images

`ghcr.io/matos-ai/matos-<composant>` pour `api`, `worker`, `exporter`, `mcp-kanban`, `migrations` et `console`. Les images sont publiées sur les tags `v*`, ou à la main (`workflow_dispatch` de `images.yaml`) ; un push sur `main` n'en publie pas. Le tag par défaut est `.Chart.AppVersion`. Pour une image publiée à la main, fixer `<composant>.image.tag` sur son `sha-<commit>`, jamais `latest`.

## Secret à créer hors du chart

Le chart ne crée aucune valeur secrète. Créer le Secret `secrets.existingSecret` (par défaut `matos`) par External Secrets, OpenBao ou sealed secret. Chaque clé porte le nom de la variable d'environnement :

| Clé | Utilisée par |
|---|---|
| `DATABASE_URL` | api, worker, mcp-kanban, migrations |
| `DELEGATION_KEY` (`openssl rand -base64 32`, identique pour api et worker) | api, worker |
| `SECRETS_KEY` (`openssl rand -base64 32`, identique pour api et worker ; chiffre les clés des fournisseurs) | api, worker |
| `EXCHANGE_CLIENT_ID`, `EXCHANGE_CLIENT_SECRET` | api, worker |
| `AGENT_CREDENTIALS` (`client=secret,...`) | api, worker |
| `PROVISIONER_CLIENT_ID`, `PROVISIONER_CLIENT_SECRET` (optionnelles ; sans elles, les agents gardent une identité en attente) | worker |
| `IGGY_USERNAME`, `IGGY_PASSWORD` | api, worker, exporter |
| `LLM_API_KEY` (optionnelle) | api, worker |

Les identifiants S3 vivent dans un second Secret, `s3.existingSecret` (par défaut `matos-s3`), avec les clés `access-key` et `secret-key` : lues par api et worker (`S3_ACCESS_KEY`, `S3_SECRET_KEY`) et, avec RustFS fourni par le chart, identifiants root de RustFS (3 caractères au moins pour la clé, 8 pour le secret).

Le proxy d'identifiants de l'Exécutant ne résout aucun nom pour les pods de tâche : ils joignent le proxy par une entrée `hostAliases` (IP résolue par le worker) et la `NetworkPolicy` du namespace des tâches n'ouvre pas le DNS. Le Service du proxy doit donc rester un `ClusterIP` à IP stable.

Les clés listées dans `secrets.optionalKeys` sont marquées `optional`. La liste lue par chaque composant se règle dans `<composant>.secretEnv`.

## Valeurs principales

| Valeur | Rôle |
|---|---|
| `image.prefix`, `<composant>.image.{repository,tag}` | image des pods |
| `api.allowedOrigins`, `api.acceptedClients`, `api.audience`, `api.consoleUrl` | `ALLOWED_ORIGINS`, `AUTH_ACCEPTED_CLIENTS`, `AUTH_AUDIENCE`, `CONSOLE_URL` (où GitHub redirige le navigateur après la création ou l'installation de l'App) |
| `config.github.{apiBase,webBase}` | `GITHUB_API_BASE`, `GITHUB_WEB_BASE` (GitHub Enterprise seulement ; chaque organisation crée sa GitHub App depuis la console) |
| `mcpKanban.publicUrl`, `config.mcpAudience`, `config.pipelineAgents` | `MCP_PUBLIC_URL`, `MCP_AUDIENCE`, `PIPELINE_AGENTS` / `MCP_ACCEPTED_AGENTS` |
| `config.iggy.{address,stream,partitions}` | `IGGY_ADDRESS`, `IGGY_STREAM`, `IGGY_PARTITIONS` |
| `worker.llm.{baseUrl,model,timeoutSecs}`, `worker.concurrency` | `LLM_*`, `WORKER_CONCURRENCY` |
| `executor.{enabled,namespace,maxTurns,deadlineSeconds,concurrency}` | `EXECUTOR_NAMESPACE`, `EXECUTOR_MAX_TURNS`, `EXECUTOR_DEADLINE_SECS`, `EXECUTOR_CONCURRENCY` |
| `egressProxy.databaseUrlSecretKey` | obligatoire avec `executor.enabled` : clé du Secret qui porte la `DATABASE_URL` du proxy, une connexion du rôle `matos_egress_proxy` (`deploy/postgres/egress-proxy-role.sql`, `SELECT` seul sur `task_grants`, `provider_credentials`, `user_provider_credentials`, `github_installations`, `github_apps`, `github_user_connections`, `github_personal_tokens`). La clé `DATABASE_URL` partagée est refusée au rendu |
| `s3.{endpoint,bucket,region,attachmentMaxBytes}` | `S3_ENDPOINT`, `S3_BUCKET`, `S3_REGION`, `ATTACHMENT_HARD_MAX_BYTES` (api et worker ; `S3_ENDPOINT` aussi sur le proxy de sortie, qui autorise l'hôte S3 pour les pièces jointes des tâches) |
| `s3.bundled.{enabled,image,persistence.size,resources}` | RustFS fourni par le chart (StatefulSet à un pod, PVC, Service `<fullname>-rustfs:9000`) |
| `config.{logFilter,logJson,otlpEndpoint}` | `LOG_FILTER`, `LOG_JSON`, `OTLP_ENDPOINT` |
| `exporter.{flushEvents,flushSecs}`, `analytics.*` | `ANALYTICS_FLUSH_EVENTS`, `ANALYTICS_FLUSH_SECS`, `ANALYTICS_URI`, volume du dataset Parquet |
| `console.config.*` | `API_URL`, `OIDC_ISSUER_URL`, `OIDC_CLIENT_ID`, `OIDC_RESOURCE`, `TRACES_URL` |
| `gateway.*` | HTTPRoutes Gateway API (`/api`, `/mcp` + `/.well-known/oauth-protected-resource`, `/`) |
| `networkPolicy.*` | NetworkPolicy par composant, dépendances externes dans `networkPolicy.external` |

`ALLOWED_ORIGINS`, `AUTH_AUDIENCE`, `MCP_PUBLIC_URL` et les URI de redirection OIDC suivent l'hôte : les changer ensemble.

`api.audience` est obligatoire : l'api refuse de démarrer sans `AUTH_AUDIENCE`, et le chart ne se rend pas sans cette valeur. Elle vaut la ressource que la console demande au login (`console.config.oidcResource`).

Le worker n'expose aucun port HTTP, donc aucune sonde. `terminationGracePeriodSeconds` vaut 90 s pour laisser finir le step en cours ; un run interrompu reprend au premier step non terminé.

## Analytics et exporter

L'`exporter` consomme le topic `runs` (groupe `analytics-exporter`) et écrit des fichiers Parquet sous `analytics.mountPath` (`events/organization_id=<uuid>/date=<jour>/part-<uuid>.parquet`). Un seul réplica, stratégie `Recreate` : deux exporters écriraient chacun leur part des événements, et un déploiement progressif en laisserait deux en parallèle. Un SIGTERM vide le tampon avant l'arrêt.

**Attention : par défaut (`analytics.persistence.enabled: false`) le dataset vit dans un `emptyDir`.** Il disparaît quand le pod est replanifié, et l'`api` (pod distinct) n'y a pas accès : les pages coûts et agents restent vides. Pour un usage réel, activer `analytics.persistence` : l'exporter monte le PVC en écriture, l'api le monte en lecture seule, ce qui demande `ReadWriteMany` (ou de placer les deux pods sur le même nœud). Seuls les répertoires locaux sont gérés ; un stockage S3 viendra plus tard.

Les événements sont livrés au moins une fois et les offsets sont validés à la lecture : la déduplication se fait à la requête, sur `event_id`. Un arrêt brutal (SIGKILL) perd au plus les événements du tampon, soit `flushEvents` ou `flushSecs` d'activité.

## Installation

```bash
helm lint deploy/helm/matos -f deploy/helm/matos/values-example.yaml
helm template matos deploy/helm/matos -f values-example.yaml | kubeconform -strict -summary -ignore-missing-schemas
helm install matos oci://ghcr.io/matos-ai/charts/matos --version <version> -n matos -f values-prod.yaml
```

En production, l'installation passe par GitOps (ArgoCD), pas par `helm install` à la main.

## Migrations et ArgoCD

Le Job `migrations` (et son ServiceAccount) porte `argocd.argoproj.io/hook: PreSync` et `hook-delete-policy: BeforeHookCreation` : il s'exécute avant les nouveaux pods, et le Job précédent est supprimé avant d'être recréé. Le Secret doit exister avant la synchronisation, puisque le hook passe avant le reste de l'Application. Hors ArgoCD, c'est un Job ordinaire à lancer avant le premier démarrage.

Les migrations doivent rester idempotentes et réversibles (`.down.sql`). Une migration qui casse les requêtes de la version précédente se livre en deux versions (expand puis contract).

## Stockage S3 (pièces jointes)

Par défaut (`s3.bundled.enabled=true`), le chart déploie un RustFS (`rustfs/rustfs`, tag épinglé) : un StatefulSet à un pod avec un PVC `s3.bundled.persistence.size`, un Service ClusterIP sur le port 9000 (console désactivée), et `S3_ENDPOINT` pointe sur ce Service si `s3.endpoint` est vide. Le Job `s3-bucket` (PostSync ArgoCD, `amazon/aws-cli` épinglé) attend RustFS puis crée `s3.bucket` s'il manque ; il est idempotent. Hors ArgoCD, c'est un Job ordinaire à lancer après le démarrage de RustFS.

Pour un autre S3, mettre `s3.bundled.enabled=false` et renseigner `s3.endpoint` (le rendu échoue sinon) ; le bucket doit déjà exister, et `networkPolicy.external.s3` ouvre les pairs et ports (443 par défaut) pour api, worker et proxy de sortie. Avec RustFS fourni, les NetworkPolicy n'ouvrent que le port 9000 vers son pod, et seuls api, worker, proxy de sortie et le Job de bucket peuvent le joindre.

Les pods de tâche ne parlent pas à S3 : ils téléchargent les URL présignées à travers le proxy de sortie. Un seul pod RustFS (volume `ReadWriteOnce`) : pas de haute disponibilité, pour la production préférer un S3 managé.

## Version du chart

Incrémenter `version` dans `Chart.yaml` à chaque changement de template ou de valeur par défaut : le workflow de publication ignore une version déjà publiée.

## Dédoublonnage (worker)

Le worker indexe les cartes dans LanceDB (`worker.vectorStore.uri`) avec le modèle d'embeddings `worker.embedding.model` (par défaut `bge-m3`, à télécharger sur l'endpoint LLM à côté du modèle de chat). Sans persistance, l'index vit dans un `emptyDir` et le worker le reconstruit à chaque démarrage à partir des cartes. Avec `worker.vectorStore.persistence.enabled=true`, le volume est en `ReadWriteOnce` et le déploiement passe en `Recreate` : un seul worker écrit l'index, donc `worker.replicaCount` reste à 1 tant que l'index n'est pas sur un stockage objet.

Une action est un doublon d'une carte dès que leur similarité cosinus atteint `worker.dedupThreshold` (0,75) et une nouvelle carte sous `worker.dedupGrayFloor` (0,65, jamais au-dessus du seuil : le worker refuse de démarrer sinon) ; entre les deux, le modèle de chat juge si l'action et la carte la plus proche sont la même tâche (un appel par action concernée, un échec compte comme « pas un doublon »).
