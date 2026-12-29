# Matos dans k3d (local)

Toute la plateforme dans un cluster k3d local `matos` : Postgres 17 et Iggy 0.9.0 (`matos-data`), FerrisKey 0.10.2 (`ferriskey`), le chart Helm (`matos`) et les Jobs de l'Exécutant (`matos-tasks`). Traefik (fourni par k3s) sert tout en HTTP sur le port 80 de la machine, et k3s applique les `NetworkPolicy`.

## Prérequis

Docker (OrbStack ou Docker Desktop), [k3d](https://k3d.io) 5.8, `kubectl`, `helm` 3, Terraform, `curl`, `jq`, `openssl`. Le port 80 de la machine doit être libre. Comptez une vingtaine de Go de disque pour les images et le cache de build.

## Démarrer

```bash
./scripts/k3d-up.sh              # crée le cluster, construit et importe les images, déploie tout
SKIP_BUILD=1 ./scripts/k3d-up.sh # réutilise les images :k3d déjà construites
```

Le script est idempotent : relancez-le après une modification. Il ne touche qu'au contexte `k3d-matos` et ne change pas le contexte courant de `kubectl`. Les secrets générés (mots de passe Postgres, Iggy, admin FerrisKey, `DELEGATION_KEY`, `SECRETS_KEY`, S3) et l'état Terraform restent dans `.tmp/k3d/` (ignoré par git), jamais affichés.

| Service | URL |
|---|---|
| Console | http://matos.localhost |
| API | http://matos.localhost/api |
| MCP Kanban | http://matos.localhost/mcp |
| FerrisKey (issuer `http://auth.localhost/realms/matos`) | http://auth.localhost |
| Console d'admin FerrisKey (utilisateur `admin`, mot de passe `FERRISKEY_ADMIN_PASSWORD` de `.tmp/k3d/secrets.env`) | http://admin.auth.localhost |

Dans le cluster, CoreDNS résout `matos.localhost`, `auth.localhost` et `admin.auth.localhost` vers Traefik (`manifests/coredns-custom.yaml`) : les pods joignent l'issuer à la même adresse que le navigateur.

## Premier utilisateur

1. Ouvrez http://matos.localhost, cliquez sur « Sign up » et créez l'utilisateur `demo`.
2. Donnez-lui le rôle `matos-admin` : `./scripts/k3d-bootstrap-ferriskey.sh` (idempotent, il ne refait que ce qui manque).
3. Déconnectez-vous puis reconnectez-vous pour que le jeton porte le rôle.

Pour un autre nom : `ADMIN_USERNAME=alice ./scripts/k3d-bootstrap-ferriskey.sh`.

## Clé LLM

Aucun modèle local : `worker.llm.baseUrl` pointe sur un hôte `.invalid`. Un admin ajoute la clé de son fournisseur dans la console, « Clés LLM » (par exemple une clé Anthropic pour Claude), puis choisit les modèles. Les clés sont chiffrées avec `SECRETS_KEY`.

## Exécutant

`executor.enabled=true` : le worker crée les Jobs dans `matos-tasks` (image `matos-executor:k3d`, Codex `matos-executor-codex:k3d`). Les pods de tâche ne sortent que par le proxy de sortie (`matos-egress-proxy`), qui se connecte à Postgres avec le rôle restreint `matos_egress_proxy`.

## Fichiers

| Fichier | Rôle |
|---|---|
| `cluster.yaml` | cluster k3d (1 serveur, 1 agent, port 80 sur la boucle locale) |
| `values-k3d.yaml` | valeurs du chart, sans secret |
| `manifests/data.yaml` | Postgres et Iggy |
| `manifests/ferriskey*.yaml` | migrations, API, webapp et Ingress de FerrisKey |
| `manifests/matos-ingress.yaml` | Ingress de `matos.localhost` (même découpage que les HTTPRoutes du chart) |
| `manifests/networkpolicy-captain.yaml` | autorise l'api (le Captain) à joindre mcp-kanban |
| `manifests/coredns-custom.yaml` | noms publics résolus vers Traefik dans le cluster |

## Arrêter

```bash
./scripts/k3d-down.sh
```

Supprime le cluster `matos` et ses volumes, rien d'autre. `.tmp/k3d/secrets.env` est conservé et réutilisé au prochain `k3d-up.sh` ; supprimez `.tmp/k3d/` pour repartir de zéro.
