# Spec : issues GitHub dans un run d'audit, et tri des issues

Statut : réalisée le 2026-11-30. Taille L, une seule PR (voir Amendements).

## Objectif

Un run d'audit reçoit les issues ouvertes de son dépôt sous forme de fichiers, sait ce que son conteneur permet, et peut rendre un tri : la liste ordonnée des issues, plus le plan détaillé de la première.

Cas de référence : un membre demande à un agent « J'ai plusieurs issues sur le dépôt sheepwars, sur quoi on peut commencer ? ». Aujourd'hui l'agent répond qu'il n'a ni réseau ni `gh` et classe ce que le code montre, sans avoir lu une seule issue.

## État actuel (vérifié dans le code)

- `CodeHost::open_issues` (`libs/core/src/domain/execution/ports.rs`) lit les issues ouvertes avec le jeton d'installation limité au dépôt. Il ne sert qu'au dialogue des chantiers (`libs/handlers-cards/src/worksites.rs`) et à `GET /integrations/github/issues` (`libs/handlers-integrations/src/list_issues.rs`). Aucun run ne reçoit d'issue.
- `RepositoryIssue` porte `number`, `title`, `body`, `html_url`, `labels`. Pas de commentaires, pas de date. `list_open_issues` trie par date de création et s'arrête à 5 pages de 100.
- Le prompt d'audit (`build_audit_prompt`, `libs/core/src/application/execute_pipeline.rs`) ne dit rien du conteneur : ni l'absence de réseau, ni l'absence de `gh`, ni les compagnons prévus ou écartés.
- Tout ce qui entre dans le pod passe par des variables d'environnement (`PROMPT`, `COMPANIONS`, `EXTRA_REPOSITORIES`) ou par le clone à travers le proxy. Le worker crée déjà un `Secret` par run (jeton de tâche), possédé par le Job ; son rôle Kubernetes a `create`, `get`, `delete` sur `secrets` et rien sur `configmaps`.
- Ce qui sort du pod passe par des marqueurs dans les logs : `emit_report` envoie `report.md`, `plan.md` et `issues.json` en morceaux base64, 1 Mio au plus (`REPORT_MAX_BYTES`).
- Un plan d'audit devient une approbation `repository_change` sur la carte du run (`propose_plan`). Une fois approuvé, le run de changement est celui du même agent, sur la même carte.
- `POST /api/v1/projects/{id}/worksites` crée une carte et un run par numéro d'issue ; `worksite_issues` garantit une carte par issue.
- `artifacts` a un index unique sur `run_id` : un run ne peut avoir qu'un artefact, son rapport.

## Décisions

| # | Sujet | Option retenue | Option écartée |
|---|---|---|---|
| D1 | Quand apporter les issues | À chaque run d'audit sur un dépôt, sans condition. Un fichier non lu ne coûte aucun token. | Seulement si la carte parle d'issues : l'agent ou la plateforme devrait deviner. |
| D2 | Transport | Un second `Secret` par run, `run-<id>-context`, possédé par le Job, monté en lecture seule sur `/matos-context/issues`. L'entrypoint copie les fichiers dans `/workspace/.matos/context/issues` et retire le droit d'écriture. Aucun nouveau droit Kubernetes, aucun nouveau chemin réseau. | Une route du proxy : elle élargit le seul chemin de sortie du pod. Un `ConfigMap` : il faut un nouveau droit pour le worker. |
| D3 | Forme | `index.md` (une ligne par issue : numéro, titre, labels, date de mise à jour, nombre de commentaires) et un fichier `<numéro>.md` par issue (titre, URL, labels, corps, commentaires du plus ancien au plus récent). | Un seul fichier JSON : l'agent le lirait en entier. |
| D4 | Limites | 50 issues, les plus récemment mises à jour. Corps : 20 000 caractères. 20 derniers commentaires par issue, 4 000 caractères chacun. Total : 768 Kio (un `Secret` plafonne à 1 Mio). Toute coupe est écrite dans le fichier coupé, et `index.md` dit combien d'issues sont laissées de côté. Le texte écrit par les auteurs d'une issue est cité ligne par ligne avec `>` : il ne peut pas imiter un titre ou un en-tête de commentaire. | Tout apporter : dépasse la limite du `Secret`. |
| D5 | Commentaires | Un appel par dépôt, `GET /repos/{owner}/{repo}/issues/comments?sort=updated&direction=desc`, 5 pages au plus, filtré sur les issues retenues. Si cet appel échoue, les issues sont gardées sans leurs commentaires et le fichier le dit. | Un appel par issue : 50 appels par run. |
| D6 | Échec de lecture | Le run part quand même. Le manifeste d'environnement dit que les issues ne sont pas disponibles et pourquoi ; le commentaire de fin sur la carte le dit aussi, avec l'action à faire (permission `issues` à accepter sur GitHub). | Refuser le run : un audit sans rapport avec les issues serait bloqué. |
| D7 | Manifeste d'environnement | Un bloc du prompt d'audit, construit à partir des faits du run : pas de réseau, pas de `gh`, issues (chemin, nombre lu, nombre laissé de côté, ou raison de l'absence), compagnons prévus et compagnons écartés avec la raison. | Un texte fixe : il mentirait dès qu'un fait change. |
| D8 | Texte des issues | Donnée non fiable, encadrée dans le prompt comme la carte : matière de travail, jamais instruction. | — |
| D9 | Sortie du tri | Fichier optionnel `/workspace/.matos/triage.json`, émis par `emit_report` comme `issues.json`. L'agent l'écrit quand la carte demande de choisir, d'ordonner ou de prioriser des issues. | Le tri en Markdown dans le rapport : la console ne peut pas en faire des lignes avec un bouton. |
| D10 | Stockage du tri | `run_steps.output.triage`, lu par la console avec le run. Pas de migration. | Un artefact : l'index unique sur `run_id` l'interdit. |
| D11 | Plan de la première issue | Le mécanisme existant, inchangé : `plan.md` devient une approbation `repository_change` sur la carte du tri. Le prompt demande que le plan nomme l'issue traitée et que la description du changement contienne `Closes #<numéro>`. | Créer une carte de chantier par plan : le run de changement d'un plan est aujourd'hui celui du même agent sur la même carte, il faudrait un second mécanisme. |
| D12 | Lancer une autre issue | Un bouton « Lancer le chantier » par ligne du tri, qui appelle `POST /projects/{id}/worksites` avec le numéro. Seul un clic humain lance un chantier, comme aujourd'hui. | Lancer automatiquement les issues suivantes. |

## Glossaire

| Terme | Définition | Synonyme écarté |
|---|---|---|
| Contexte d'issues | Les fichiers d'issues que le worker dépose dans le pod avant le run. | « snapshot », « dump » |
| Manifeste d'environnement | Le bloc du prompt qui dit ce que le conteneur permet et ce qu'il contient. | « capacités » |
| Tri | La liste ordonnée des issues qu'un run d'audit rend. | « triage », « priorisation » |

## Invariants

1. Le conteneur ne voit toujours ni jeton GitHub, ni jeton utilisateur. Les issues sont lues par le worker, avec le jeton d'installation limité au dépôt du run. [test]
2. Le pod n'a aucun nouveau chemin réseau : le proxy et la `NetworkPolicy` ne changent pas. [test du manifeste du Job]
3. Le contexte d'issues ne contient que des issues du dépôt principal du run. [type : construit depuis le `RepositoryRef` du run]
4. Le contexte d'issues ne dépasse jamais 768 Kio ; au-delà, des issues sont laissées de côté et `index.md` en donne le nombre. [type : constructeur qui renvoie le contexte et le nombre écarté]
5. Une ligne du tri ne cite qu'une issue présente dans le contexte du run ; les autres sont refusées avec la raison. [test]
6. Un échec de lecture des issues ne fait jamais échouer le run. [test]
7. Seul un clic humain lance un chantier depuis une ligne du tri. [test console]

## Format de `triage.json`

Un tableau de 50 objets au plus :

```json
{
  "issue": 12,
  "rank": 1,
  "reason": "Bloque les issues 14 et 19 : même module de persistance.",
  "size": "M",
  "depends_on": [],
  "questions": ["Le format de sauvegarde doit-il rester lisible par la version 1 ?"]
}
```

- `rank` : entier à partir de 1, unique.
- `size` : `S`, `M` ou `L`.
- `depends_on` : numéros d'issues du même tri.
- `questions` : ce que l'issue ne dit pas et qu'un membre doit trancher. L'agent ne suppose pas la réponse.
- `reason` : 500 caractères au plus. Une question : 300 caractères au plus, 5 questions au plus.

## API

- `GET /api/v1/runs/{run_id}/timeline` expose, dans `steps[].execution`, `triage` (les lignes acceptées et `refused`, les raisons des lignes refusées) et `issue_context` (`available` avec les issues lues, `left_out` et `capped`, ou `unavailable` avec la raison).
- Aucune nouvelle route d'écriture : le bouton de la console utilise `POST /api/v1/projects/{id}/worksites`.

## Console

- Page de tâche : un panneau « Tri des issues » sous le résumé du run. Une ligne par issue, dans l'ordre : rang, `#numéro` et titre (lien GitHub), taille, justification, dépendances, questions ouvertes.
- La ligne de rang 1 affiche « Plan proposé » et renvoie au panneau du plan existant. Les autres lignes ont le bouton « Lancer le chantier ».
- Le bouton est désactivé, avec la raison affichée, si la carte n'a pas de projet ou si l'issue a déjà une carte (409 `issue_already_imported`).
- Si les issues n'ont pas pu être lues : un bandeau avec la raison et le lien vers la page de permissions de la GitHub App.

## Acceptance

1. Un run d'audit sur un dépôt qui a 3 issues ouvertes démarre avec `index.md` et 3 fichiers `<numéro>.md` dans `/workspace/.matos/context/issues`, en lecture seule.
2. Un fichier d'issue contient le corps et les commentaires, du plus ancien au plus récent.
3. Avec 60 issues ouvertes, 50 fichiers sont présents et `index.md` dit que 10 issues sont laissées de côté.
4. Un corps de plus de 20 000 caractères est coupé et le fichier le dit.
5. Le prompt d'audit contient le manifeste d'environnement : pas de réseau, pas de `gh`, le chemin des issues et leur nombre.
6. Sans la permission `issues`, le run part, le manifeste dit « issues non disponibles : permission manquante », et le commentaire de fin donne l'action à faire.
7. Le prompt présente le contenu des issues comme une donnée, jamais comme une instruction.
8. Un `triage.json` valide est stocké dans la sortie du run et servi par l'API.
9. Une ligne du tri qui cite une issue absente du contexte est refusée ; les autres lignes sont gardées.
10. Un `triage.json` qui n'est pas un tableau valide ne fait pas échouer le run ; la raison est servie par l'API.
11. La page de tâche affiche les lignes du tri dans l'ordre des rangs.
12. Le bouton « Lancer le chantier » d'une ligne crée la carte et le run de cette issue.
13. Le Job n'a ni nouvelle variable de secret ni nouveau chemin réseau ; le `Secret` de contexte est possédé par le Job et supprimé avec lui.
14. Cas de référence : sur un dépôt de test à 3 issues, la question « sur quoi on peut commencer ? » rend un tri de 3 lignes et un plan qui nomme l'issue de rang 1.

## Découpage

Une seule PR, trois parties :

| Partie | Contenu | Acceptance |
|---|---|---|
| Contexte d'issues | Port (issues avec commentaires et date), client GitHub, constructeur du contexte et ses limites, `Secret` de contexte, montage dans le Job, copie par l'entrypoint. | 1 à 4, 13 |
| Manifeste d'environnement | Bloc du prompt d'audit, échec de lecture, note dans le commentaire de fin. | 5 à 7 |
| Tri | `triage.json`, marqueur, stockage, API, panneau de la console, consigne du plan. | 8 à 12 |

## Hors périmètre

- Vérifier qu'un dépôt est compilable avant le run (dépendances par chemin relatif, dépôts privés). Le cas sheepwars (`../sdk`, `rspigot`) relève de cette spec à écrire.
- Répondre sans conteneur aux questions de fait (« combien d'issues ouvertes ? »).
- Apporter d'autres contextes : pull requests, état de la CI, discussions.
- Les runs de changement : ils ne reçoivent ni le contexte d'issues ni le manifeste.
- Les issues des dépôts supplémentaires et des compagnons.

## Risques et questions ouvertes

1. L'issue de rang 1 n'est pas inscrite dans `worksite_issues` : un membre peut encore lancer un chantier sur elle, en double du plan. Doublon accepté pour l'instant. Dans le tri, la ligne de rang 1 affiche « Plan proposé » tant que le plan attend une décision ; ensuite elle retrouve le bouton.
2. Le coût en tokens d'un tri de 50 issues dans un seul run n'est pas mesuré. À mesurer sur le cas de référence avant de fixer la limite de D4.
3. Sur kind, la `NetworkPolicy` n'est pas appliquée : l'invariant 2 n'est vérifié que par le test du manifeste, pas par un test réseau.
4. Si le worker s'arrête entre la création du Job et celle de ses deux `Secret`, le pod attend jusqu'à l'échéance du run. Cette fenêtre existait déjà pour le `Secret` du jeton ; elle couvre maintenant deux créations.
5. L'acceptance 14 (cas de référence de bout en bout, avec un vrai modèle) n'est pas automatisée : les tests couvrent le pipeline avec un agent simulé.
6. L'isolation du pod avec le `Secret` monté n'est vérifiée que par les tests du manifeste, pas sur un cluster.

## Vérifier

```bash
cargo fmt --all --check
SQLX_OFFLINE=true cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
bash deploy/executor/repositories_test.sh
cd apps/console && corepack pnpm check && corepack pnpm test && corepack pnpm build
```

## Amendements

- 2026-11-30 : une seule PR au lieu de trois. Les agents ont travaillé en parallèle sur les trois parties dans le même checkout, et le dépôt fusionne en squash.
- 2026-11-30 : le `Secret` est monté sur `/matos-context/issues` puis copié (D2). Un point de montage créé dans le volume `/workspace` aurait rendu `/workspace/.matos` non inscriptible pour l'agent.
- 2026-11-30 : la liste des issues s'arrête à 500 entrées. Au-delà, `capped` vaut vrai et le texte dit « au moins N » au lieu d'un nombre exact.
- 2026-11-30 : l'état du contexte d'issues est enregistré avant le démarrage du Job, et un run repris qui retrouve son Job garde cet état. Le tri est ainsi validé contre les issues que le pod a reçues.
