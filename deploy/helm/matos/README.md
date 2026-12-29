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
| `GITHUB_WEBHOOK_SECRET` (optionnelle ; le secret du webhook de l'App GitHub, sans lui `POST /api/v1/github/webhook` répond 404) | api |
| `NOTIFY_SMTP_URL` (optionnelle, `smtps://utilisateur:mot-de-passe@hôte:465`) | worker |
| `NOTIFY_SLACK_BOT_TOKEN`, `NOTIFY_SLACK_SIGNING_SECRET` (optionnelles, à fournir ensemble) | api, worker |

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
| `executor.{enabled,namespace,maxTurns,deadlineSeconds,concurrency}`, `executor.limits.{cpu,memory,ephemeralStorage}`, `executor.volumes.{workspace,tmp}` | `EXECUTOR_NAMESPACE`, `EXECUTOR_MAX_TURNS`, `EXECUTOR_DEADLINE_SECS`, `EXECUTOR_CONCURRENCY`, `EXECUTOR_CPU_LIMIT`, `EXECUTOR_MEMORY_LIMIT`, `EXECUTOR_STORAGE_LIMIT`, `EXECUTOR_WORKSPACE_SIZE`, `EXECUTOR_TMP_SIZE` |
| `executor.cache.{storageClass,size,slots,bindTimeoutSeconds}` | `EXECUTOR_CACHE_STORAGE_CLASS`, `EXECUTOR_CACHE_SIZE`, `EXECUTOR_CACHE_SLOTS`, `EXECUTOR_CACHE_BIND_TIMEOUT_SECS` : cache de build par dépôt (PVC `ReadWriteMany` créé par le worker, monté sur `/cache` des pods de tâche). `storageClass` vide désactive le cache. Purge : `kubectl -n <namespace> delete pvc -l matos.dev/cache=build` |
| `egressProxy.databaseUrlSecretKey` | obligatoire avec `executor.enabled` : clé du Secret qui porte la `DATABASE_URL` du proxy, une connexion du rôle `matos_egress_proxy` (`deploy/postgres/egress-proxy-role.sql`, `SELECT` seul sur `task_grants`, `provider_credentials`, `user_provider_credentials`, `github_installations`, `github_apps`, `github_user_connections`, `github_personal_tokens`). La clé `DATABASE_URL` partagée est refusée au rendu |
| `s3.{endpoint,bucket,region,attachmentMaxBytes}` | `S3_ENDPOINT`, `S3_BUCKET`, `S3_REGION`, `ATTACHMENT_HARD_MAX_BYTES` (api et worker ; `S3_ENDPOINT` aussi sur le proxy de sortie, qui autorise l'hôte S3 pour les pièces jointes des tâches) |
| `s3.bundled.{enabled,image,persistence.size,resources}` | RustFS fourni par le chart (StatefulSet à un pod, PVC, Service `<fullname>-rustfs:9000`) |
| `worker.consoleUrl`, `worker.notifications.emailFrom` | `CONSOLE_URL` (liens des notifications, sans lui aucune notification ne part), `NOTIFY_EMAIL_FROM` (expéditeur des e-mails) |
| `config.{logFilter,logJson,otlpEndpoint}` | `LOG_FILTER`, `LOG_JSON`, `OTLP_ENDPOINT` |
| `exporter.{flushEvents,flushSecs}`, `analytics.*` | `ANALYTICS_FLUSH_EVENTS`, `ANALYTICS_FLUSH_SECS`, `ANALYTICS_URI`, volume du dataset Parquet |
| `console.config.*` | `API_URL`, `OIDC_ISSUER_URL`, `OIDC_CLIENT_ID`, `OIDC_RESOURCE`, `TRACES_URL` |
| `gateway.*` | HTTPRoutes Gateway API (`/api`, `/mcp` + `/.well-known/oauth-protected-resource`, `/`) |
| `networkPolicy.*` | NetworkPolicy par composant, dépendances externes dans `networkPolicy.external`. Obligatoire avec `executor.enabled` : sans elle, le rendu est refusé, car tout pod du cluster joindrait le proxy de sortie |

`ALLOWED_ORIGINS`, `AUTH_AUDIENCE`, `MCP_PUBLIC_URL` et les URI de redirection OIDC suivent l'hôte : les changer ensemble.

`api.audience` est obligatoire : l'api refuse de démarrer sans `AUTH_AUDIENCE`, et le chart ne se rend pas sans cette valeur. Elle vaut la ressource que la console demande au login (`console.config.oidcResource`). Un client public (console, CLI) doit l'envoyer comme paramètre `resource` (RFC 8707) sur les requêtes d'autorisation/device et de token, sinon `aud` ne correspond pas et l'api répond 401.

Le worker n'expose aucun port HTTP, donc aucune sonde. `terminationGracePeriodSeconds` vaut 90 s pour laisser finir le step en cours ; un run interrompu reprend au premier step non terminé.

## Notifications (Slack, e-mail)

Le worker prévient un membre quand une validation, une question d'agent ou un run échoué l'attend : la validation va à qui a lancé le run qui la demande (à défaut, au créateur de la carte), comme dans la boîte de réception ; la question et le run échoué vont à qui a lancé le run. Chaque membre choisit ses canaux et ses événements dans la console (Mes clés LLM › Notifications, `GET`/`PUT /api/v1/me/notifications`). Un canal reste coupé tant que ses deux réglages ne sont pas fournis, et rien ne part sans `worker.consoleUrl`.

**Confidentialité** : par défaut, seuls le titre de la carte et un lien vers la console quittent Matos. Le résumé de la validation ou de la question (500 caractères au plus) n'est ajouté que pour un membre qui coche « Inclure le contenu ». Chaque envoi est tenté trois fois au plus (30 s, puis 2 min d'écart) ; un échec est journalisé, jamais bloquant, et un membre ne reçoit qu'un message par événement et par canal (`notification_deliveries`).

**E-mail** : clé `NOTIFY_SMTP_URL` du Secret (`smtps://utilisateur:mot-de-passe@hôte:465`, ou `smtp://…:587?tls=required` pour STARTTLS) et `worker.notifications.emailFrom` (`NOTIFY_EMAIL_FROM`, par exemple `Matos <matos@example.com>`). Le message est en texte brut : le type d'attente, le titre et le lien. Avec `networkPolicy.enabled`, `networkPolicy.external.smtp` (465 et 587 par défaut) ouvre la sortie du worker vers le relais.

**Slack** : créer une Slack App dans l'espace de travail (https://api.slack.com/apps, « From scratch »).

1. OAuth & Permissions › Bot Token Scopes : `chat:write` et `im:write`. Installer l'App dans l'espace de travail, puis copier le « Bot User OAuth Token » (`xoxb-…`) dans la clé `NOTIFY_SLACK_BOT_TOKEN`.
2. Basic Information › App Credentials : copier le « Signing Secret » dans la clé `NOTIFY_SLACK_SIGNING_SECRET`.
3. Interactivity & Shortcuts : activer, avec pour Request URL l'URL publique de l'api suivie de `/api/v1/slack/interactions` (par exemple `https://matos.example.com/api/v1/slack/interactions`, servie par la route `/api` du Gateway).

Chaque membre renseigne son identifiant Slack (profil Slack › ⋮ › « Copier l'ID du membre », de la forme `U0123ABCD`) et active Slack dans ses notifications. Le message d'une validation porte les boutons « Approuver » et « Refuser » : l'api vérifie la signature Slack (HMAC-SHA256, 5 minutes au plus), retrouve le membre par son identifiant Slack, puis décide la validation en son nom avec la même politique que la console. Les rôles FerrisKey ne voyagent pas avec un clic Slack : une validation qui demande d'être admin renvoie le membre vers la console. Un utilisateur Slack non relié reçoit un message visible de lui seul, sans effet. Sans les deux clés Slack, la route répond 404.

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
