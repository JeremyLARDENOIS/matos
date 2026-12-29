# Architecture Matos

Statut : **MVP en place** (jalon 1 fonctionnel de bout en bout). Les conventions de code sont dans `docs/CONVENTIONS.md` (décisions `D<n>`), les choix d'architecture en fin de document (décisions `A<n>`), et les manques côté FerrisKey dans `docs/ferriskey-needs.md`.

## 1. Workspace

Aligné sur mestier (un crate `core` hexagonal). Les adapters lourds sont isolés dans des crates dédiés (D2). Les noms de package sont préfixés `matos-` (D6).

```
apps/
  api/                 axum : API REST de la console, OpenAPI, WebSocket temps réel, lecture des coûts
  worker/              relais outbox → Iggy, orchestrateur des runs, indexeur des cartes (LanceDB), balayages (approbations, budgets, routines)
  mcp-kanban/          rmcp : serveur MCP Kanban, outil des agents de la boucle Rig
  egress-proxy/        proxy de sortie des exécutions : jeton de tâche, filtrage, clés, budget
  exporter/            événements de run (Iggy) → Parquet
  console/             React 19 + TanStack (même stack que mestier/webapp)
libs/
  args/                config clap partagée
  common/              ids newtypes, CoreError
  events/              enveloppe d'événement et catalogue (runs, cartes) ; ne dépend pas de core
  macros/              #[transactional], #[repository]
  telemetry/           init OTel (spans), propagation traceparent, signal d'arrêt
  auth/                vérification JWT FerrisKey multi-realm, token exchange RFC 8693
  github/              client GitHub (App, dépôts, issues, pull requests)
  integrations/        actions d'intégrations externes (MCP, n8n, Odoo)
  core/
    domain/            organization, transcript, run (+ étapes), card, agent, crew, execution, approval, budget, routine, worksite, routing, provider, project, authorization, event, ...
    application/       MatosUseCase (méthodes #[transactional]), MeetingPipeline, ExecutePipeline, pipelines d'agents
    infrastructure/    postgres (repositories, outbox, relais), autorisation, coffre de délégations
  runner-kube/         adapter TaskRunner : Job Kubernetes par exécution
  handlers/            AppState, ApiError, middleware d'authentification
  handlers-*/          routes HTTP par domaine : identity, runs, cards (+ chantiers), realtime, analytics, audit (coûts, budgets), approvals, routines, providers, team, clients, conversations, inbox, integrations, skills, sources, artifacts, attachments, transcriptions, mcp
  bus-iggy/            adapter EventBus (Iggy)
  runtime-rig/         adapter AgentRuntime et Embedder ; seul crate qui dépend de Rig
  vector-lancedb/      adapter VectorStore (LanceDB)
  analytics/           écriture Parquet et requêtes DataFusion
migrations/            sqlx, réversibles
deploy/                Terraform FerrisKey, init Postgres, chart Helm, image de l'Exécutant, cluster kind
```

Dépendances : `apps → handlers-* → core ← {bus-iggy, runtime-rig, vector-lancedb, auth}`. Les ports vivent dans `core/domain` ; les adapters les implémentent ; seuls les binaires connaissent les types concrets (alias de type, comme `MestierAuthorizer` dans mestier). Le port `Analytics` vit dans `libs/analytics` : c'est un côté lecture qui n'écrit aucune donnée métier.

## 2. Domaine

| Entité | Champs clés | Notes |
|---|---|---|
| `Transcript` | `id`, `org_id`, `submitted_by`, `title`, `body`, `created_at` | Texte brut, immuable. |
| `Run` | `id`, `org_id`, `transcript_id`, `initiated_by`, `status`, `pipeline`, `created_at`, `finished_at` | Machine à états persistée. |
| `Step` | `id`, `run_id`, `agent_id`, `seq`, `attempt`, `status`, `input`, `output`, `tokens_in`, `tokens_out`, `cost_micros`, `latency_ms`, `trace_id` | Une exécution d'agent. Une ligne par `(run_id, seq)` : un nouvel essai réécrit la ligne. |
| `Agent` | `id`, `org_id`, `kind`, `client_id` (FerrisKey), `model`, `prompt_version` | Un client FerrisKey par agent. |
| `Card` | `id`, `org_id`, `title`, `description`, `column`, `version`, `provenance`, `created_by_run` | `provenance = { transcript_id, start, end, quote }` : le passage exact. |

### Machine à états du `Run`

```mermaid
stateDiagram-v2
  [*] --> Queued
  Queued --> Running: worker prend le run
  Running --> Running: step terminé, step suivant
  Running --> Succeeded: dernier step OK
  Running --> Failed: step en échec après N tentatives
  Queued --> Cancelled
  Running --> Cancelled
  Succeeded --> [*]
  Failed --> [*]
  Cancelled --> [*]
```

Pipeline MVP : `Extract → Deduplicate → Write`. Chaque transition est une méthode du domaine (`Run::start`, `Run::complete_step`, ...) qui refuse les transitions invalides et produit un événement.

Colonnes Kanban : `Proposed → Todo → InProgress → Done`, plus `Rejected`. Seul un humain fait sortir une carte de `Proposed`. Cette règle est vérifiée par le PDP, pas seulement par l'UI.

## 3. Ports et adapters

| Port (`core/domain`) | Adapter MVP | Crate |
|---|---|---|
| `AgentRuntime` | Rig + rig-rmcp. Aucun type Rig dans la signature du port. | `runtime-rig` |
| `LlmEndpoint` | HTTP OpenAI-compatible (vLLM en prod, Ollama en dev) | `llm` |
| `EventBus` | Iggy | `bus-iggy` |
| `VectorStore` | LanceDB | `vector-lancedb` |
| `RunRepository`, `StepRepository`, `TranscriptRepository`, `CardRepository` | Postgres, sqlx `query!` | `core/infrastructure/postgres` |
| `Authorizer` | PDP AuthZEN FerrisKey (`POST /realms/{realm}/authzen/access/v1/evaluation`, voir A9) | `authz` |
| `Analytics` | DataFusion sur des fichiers Parquet | `analytics` |

## 4. Flux : transcript → run → cartes

```mermaid
sequenceDiagram
  autonumber
  actor U as Utilisateur
  participant C as Console
  participant API as apps/api
  participant PG as Postgres
  participant IG as Iggy
  participant W as apps/worker
  participant LLM as LlmEndpoint
  participant V as LanceDB
  participant MCP as apps/mcp-kanban
  participant PDP as FerrisKey PDP

  U->>C: dépose le transcript
  C->>API: POST /api/v1/transcripts (Bearer user)
  API->>PDP: evaluate(user, transcript.create, org)
  API->>PG: tx: Transcript + Run(Queued) + outbox(RunQueued)
  API-->>C: 202 { run_id }
  PG-->>IG: relais outbox → topic runs (A1)
  IG->>W: RunQueued
  W->>PG: Run → Running, Step 1 (Extract)
  W->>LLM: Extracteur : transcript → actions JSON typées
  W->>IG: StepCompleted
  W->>LLM: embeddings des actions
  W->>V: Dédoublonneur : plus proches cartes existantes
  W->>IG: StepCompleted
  W->>MCP: Rédacteur : create_card / update_card (jeton délégué)
  MCP->>PDP: evaluate(agent act-for user, card.create, org)
  MCP->>PG: tx: Card(Proposed) + outbox(CardProposed) + audit
  W->>PG: Run → Succeeded
  IG-->>API: CardProposed, StepCompleted
  API-->>C: WebSocket : nouvelle carte, timeline
```

Outbox (A1, en place) : `with_tx_emitting` écrit les événements émis dans `outbox_events` **dans la transaction métier**, puis `pg_notify('outbox_events')`, livré au commit seulement. Le relais (`OutboxRelay`, dans `apps/worker`) se réveille sur la notification, ou toutes les 2 s en secours. Il verrouille un lot (`FOR UPDATE SKIP LOCKED`), le publie dans Iggy puis marque `published_at`. Si le process meurt entre la publication et le marquage, le lot est republié : la livraison est *at least once*, et les consommateurs dédupliquent sur `EventEnvelope.id` (aussi utilisé comme id de message Iggy). Topologie Iggy : stream `matos`, un topic par `Topic` (`runs`), 3 partitions, clé de partition = `run_id`, ce qui garde l'ordre des événements d'un même run.

Autorisation (en place) : le port `Authorizer` est de forme AuthZEN (sujet, action, ressource, acteur). `evaluate_all` vérifie plusieurs écritures en une fois. Le seul moteur de production est `AuthzenAuthorizer` (enum `PolicyEngine`), qui interroge le PDP AuthZEN du realm de l'organisation (`{issuer}/authzen/access/v1/evaluation`, ou `evaluations` pour un lot), authentifié par un jeton `client_credentials` du client `matos-api` (rôle `matos-pdp`, jeton gardé jusqu'à son expiration). Un PDP injoignable ou une réponse invalide donnent un refus `pdp_unavailable`, sans moteur de repli et sans cache de décisions. `AuditedAuthorizer` enregistre chaque décision, refus compris. Le schéma et les politiques Cedar vivent dans `deploy/ferriskey/authz/` ; `deploy/ferriskey/authz/push.sh` les pousse dans le realm de façon idempotente (étiquette `managed_by=matos`, seules les politiques ainsi étiquetées sont créées, mises à jour ou supprimées), appelé par `scripts/bootstrap-ferriskey.sh`. Les variantes `DenyAll` (le proxy de sortie, qui ne décide rien) et `Cedar` (`CedarPolicyEngine`, feature `test-policies`, évalue ces mêmes politiques en processus pour les tests) ne servent pas en production ; `libs/core/tests/fixtures/authz_parity.jsonl` fige les décisions attendues. Il est vérifié avant chaque écriture et chaque lecture dans les services de domaine.

Durabilité : Postgres est la source de vérité de l'état du `Run`. Iggy transporte chaque transition. Au redémarrage, le worker relit les runs `Running` et reprend au premier step non terminé. Rejouer un run revient à relire son topic depuis l'offset 0 ; les steps sont idempotents par `(run_id, seq)` (contrainte `UNIQUE`, écriture en `ON CONFLICT DO UPDATE`).

Agents d'itération : ils consomment `CardEvent` (`CardApproved`, `CardRefineRequested`) et créent un `Run` dont le pipeline ne contient qu'un step. Le mécanisme est le même.

## 5. Flux d'identité

Vérifié de bout en bout contre FerrisKey `sha-ab8a2b8` (le 2026-10-16).

```mermaid
sequenceDiagram
  autonumber
  actor U as Utilisateur
  participant C as Console (client public)
  participant FK as FerrisKey (realm de l'org)
  participant API as apps/api (matos-api)
  participant W as worker (matos-agent-writer)
  participant MCP as mcp-kanban (matos-mcp)
  participant PDP as Authorizer (local, audité)

  U->>C: login
  C->>FK: Authorization Code + PKCE, resource=http://localhost:4100 (RFC 8707)
  FK-->>C: token { sub: U, azp: console, aud: [http://localhost:4100] }
  C->>API: requêtes Bearer
  Note over API: issuer connu (organizations) puis signature, exp, aud = AUTH_AUDIENCE, azp accepté
  API->>FK: token exchange (impersonation) subject = token U, audience = matos-agent-writer
  Note over API,FK: matos-api possède la ressource http://localhost:4100, donc il est partie au token de U
  FK-->>API: token { sub: U, azp: api, aud: [agent-writer] }, même exp
  W->>FK: client_credentials → actor_token { sub: compte de service, azp: agent-writer }
  W->>FK: token exchange (délégation) subject = token précédent, actor = actor_token, audience = matos-mcp
  FK-->>W: token { sub: U, azp: agent-writer, aud: [matos-mcp], act: { client_id: agent-writer } }, même exp
  W->>MCP: tools/call create_card (Bearer délégué)
  MCP->>MCP: issuer connu, signature, aud = matos-mcp, act présent (sinon 403 delegation_required)
  MCP->>PDP: evaluate(subject = U, actor = agent-writer, card.create, run_id)
  PDP-->>MCP: allow / deny, écrit dans authorization_decisions
```

- Un realm FerrisKey par organisation. L'API accepte plusieurs issuers, connus via la table `organizations`.
- Vérification d'un token (`libs/auth`), dans cet ordre :
  1. lecture de `iss` sans vérification ;
  2. l'issuer doit appartenir à une organisation, sinon 401 (aucune clé n'est jamais récupérée chez un issuer inconnu) ;
  3. JWKS obtenu via la découverte OIDC, en cache par issuer, re-fetch au plus une fois par 30 s sur `kid` inconnu ;
  4. signature RS256, `iss`, `exp` (30 s de tolérance), `typ = Bearer`, `aud` (API : `AUTH_AUDIENCE` ; MCP : `matos-mcp`) ;
  5. `azp` dans la liste des clients acceptés ; pour un token délégué, c'est le `client_id` de l'acteur courant (`act`) qui compte.
- La console utilise le flux Authorization Code + PKCE, avec `redirect_uri = /callback` et `resource` (RFC 8707). La route `/callback` est hors du layout authentifié : elle traite le `code`, puis renvoie vers la page demandée au départ (`returnTo`, chemin local uniquement).
- La CLI `matos` (client public `matos-cli`, ajouté à `AUTH_ACCEPTED_CLIENTS`) se connecte par le device authorization grant (RFC 8628). Un client public (console, CLI) doit envoyer l'audience de l'API (`AUTH_AUDIENCE`) comme paramètre `resource` (RFC 8707) sur les requêtes d'autorisation/device et de token, sinon `aud` ne correspond pas et l'API répond 401.
- Découverte : `GET /api/v1/auth/config` (publique) renvoie `{"issuers": [...], "client_id": "matos-cli", "resource": "<AUTH_AUDIENCE>"}`, `issuers` étant les issuers distincts et triés des organisations (jamais leurs slugs ni ids) et `client_id` venant de `AUTH_CLI_CLIENT_ID`. `?organization=<slug>` restreint à l'issuer de cette organisation, 404 si elle est inconnue ou sans issuer. Exemple : `curl http://localhost:4100/api/v1/auth/config?organization=demo`. Absente avec `AUTH_PROVIDER=none`.
- Provisioning : `deploy/ferriskey/terraform` (realm, clients) et `scripts/bootstrap-ferriskey.sh` (`allowed_resources`, propriétaire de la ressource API, `token_exchange_enabled`, policies `api → agent` en impersonation et `agent → matos-mcp` en délégation).
- Chaque jeton de la chaîne garde l'`exp` du jeton de l'utilisateur (30 min sur la stack locale) : voir A2 et `docs/ferriskey-needs.md`, besoin 2.
- Jetons d'API pour la CI (`POST/GET /api/v1/tokens`, `DELETE /api/v1/tokens/{id}`) :
  - un membre connecté crée un jeton opaque `mat_…`. Le secret est montré une seule fois, et seul son SHA-256 est stocké (`api_tokens`) ;
  - le middleware reconnaît le préfixe `mat_` avant toute lecture de JWT. Le jeton agit comme le membre qui l'a créé, dans son organisation, sans rôle de realm (jamais administrateur) ;
  - scopes : `matos:read` n'autorise que GET, HEAD et OPTIONS (sinon 403) ; `matos:write` autorise toutes les méthodes ;
  - durée de vie : 90 jours par défaut, entre 60 s et 366 jours. Au plus 50 jetons actifs par membre ;
  - un jeton d'API ne crée ni ne révoque de jeton, et un agent ne gère pas les jetons. Un membre voit et révoque les siens, un administrateur tous ceux de l'organisation ;
  - un jeton d'API n'a pas de jeton FerrisKey à échanger : une action qui délègue à un agent (token exchange) échoue avec ce jeton.
- Le MCP Kanban est une ressource protégée : métadonnées RFC 9728 (`/.well-known/oauth-protected-resource`), challenge `WWW-Authenticate: Bearer resource_metadata=…`, comme `mestier/apps/mcp-gateway`. Il est sans état : chaque requête porte son jeton.
- Règles des agents (politiques Cedar de `deploy/ferriskey/authz/`) :
  - ils proposent, lisent et commentent ;
  - ils modifient une carte tant qu'elle n'est ni terminée ni rejetée ;
  - ils ne sortent jamais une carte de « Proposé », et ne déplacent jamais une carte vers « Proposé » ou « Rejeté » ;
  - une carte proposée par un agent cite obligatoirement le passage exact du transcript (vérifié caractère par caractère).

## 5 bis. Exécution d'un run (`MeetingPipeline`, `apps/worker`)

- Iggy réveille l'orchestrateur, Postgres décide : un run ne s'exécute qu'une fois réclamé en base (`FOR UPDATE SKIP LOCKED`, `heartbeat_at`). Un balayage toutes les 30 s rattrape les événements perdus et les runs abandonnés : un run `running` sans heartbeat depuis 15 min est repris par un autre worker.
- Chaque étape est enregistrée dans `run_steps` et validée en base avant la suivante ; aucun appel au modèle ne se fait dans une transaction. Un run repris saute les étapes déjà réussies et réutilise la sortie stockée de l'extraction.
- Extract : le modèle renvoie des actions typées et des citations ; `locate` les retrouve dans le transcript (espaces, casse et apostrophes tolérés), et la citation stockée est toujours le texte exact du transcript. Une action introuvable est écartée et comptée.
- Deduplicate (`deduplicator`) : chaque action est comparée aux cartes de l'organisation indexées dans LanceDB (embeddings `bge-m3` via le même endpoint, cartes rejetées exclues). Score ≥ 0,75 : doublon ; < 0,65 : nouvelle carte ; entre les deux, le modèle juge « même tâche ? » et sa raison est gardée dans la sortie de l'étape. Un doublon ne crée pas de carte : le code commente la carte existante (« Mentionné à nouveau… »). Le worker indexe chaque carte créée ou modifiée (consommateur `card-indexer` sur le topic `cards`). Limite connue : une reformulation lointaine (score < 0,65, par ex. « Mettre en ligne les nouveaux tarifs » / « Mettre à jour la page de prix », 0,61) n'est pas reconnue.
- Write : l'agent Rédacteur n'a qu'un outil, `propose_card(action_index, title, description)`. La provenance, le `run_id` et le jeton viennent du code, jamais du modèle, et une action ne donne qu'une carte.
- Réessais : 3 tentatives avec backoff pour les erreurs transitoires (modèle ou FerrisKey injoignable) ; un refus ou une sortie invalide échoue tout de suite, avec la raison stockée sur le run.
- Coût : tokens × prix par million (`LLM_PRICE_*`, 0 pour Ollama), par étape. L'exporteur (`apps/exporter`) écrit les événements de run en Parquet ; l'API les interroge avec DataFusion (`/api/v1/analytics/costs`, `/api/v1/agents`).
- Rapports de coût sur une période : `GET /api/v1/analytics/costs/{projects,agents,tasks,users,days}` (`days` : dépense par jour UTC) (`libs/handlers-audit`, autorisation `Action::AuditRead`). Ils lisent Postgres (`run_steps`, jointures runs, cartes, projets), sur `[from, to[` (30 jours par défaut), filtrables par `agent_id` et `card_id` (404 si l'id n'est pas de l'organisation). `/api/v1/analytics/costs` continue de lire le Parquet.
- Timeline : `GET /api/v1/runs/{id}/timeline` (étapes, appels d'outils, décisions du PDP, totaux) ; page `/runs/$runId` dans la console, avec un lien vers la trace Jaeger.

## 6. Exécutant

Spec : `docs/specs/2026-10-claude-code-executor.md`, avec `docs/specs/2026-11-executions-multi-depots.md`, `docs/specs/2026-11-contexte-issues-et-tri.md` et `docs/specs/2026-11-identite-github-des-membres.md`.

Sur une carte en « À faire », un clic humain confie le travail à un agent de code. Le run n'a qu'un step `Execute`, traité par `ExecutePipeline` (`libs/core/src/application/execute_pipeline.rs`) dans le worker. Le code tourne dans un Job Kubernetes jetable ; le worker, hors du conteneur, prépare, lit le flux, pousse la vérification et ouvre la pull request. L'Exécutant n'a ni client FerrisKey ni jeton utilisateur : `matos-agent-executor` n'est que l'`actor` des décisions et des commentaires que le worker écrit pour lui.

| Élément | Où | Rôle |
|---|---|---|
| `TaskRunner` | `libs/core/src/domain/execution/ports.rs` | Port : `start`, `attach`, `follow`, `delete`. |
| `KubeTaskRunner` | `libs/runner-kube` | Adapter : construit le Job (`manifest.rs`), un `Secret` par run avec `MATOS_TASK_TOKEN`, un `Secret` de contexte (`context_secret_name`), lit les logs du pod (`logs.rs`). Le nom du Job dérive de l'id du run, ce qui permet la reprise. |
| Image et scripts | `deploy/executor/` | `Dockerfile`, `entrypoint.sh` et ses scripts : `repositories.sh`, `companions.sh`, `toolchain.sh`, `attachments.sh`, `guard.sh`, `checkpoint.sh`, `harness.sh`. Chaque script a son `*_test.sh`. |
| `TaskGrant` | table `task_grants` | Autorisation d'une exécution (dépôt, branche, modèle, compagnons, dépôts modifiables, identité Git). Le proxy la lit. |

Le pod ne joint que le proxy de sortie (§7). Il reçoit un jeton de tâche, jamais la clé du fournisseur ni un jeton GitHub. Durée (`EXECUTOR_DEADLINE_SECS`) et tours (`EXECUTOR_MAX_TURNS`) sont bornés ; `EXECUTOR_CONCURRENCY` borne les exécutions simultanées par worker, les autres restent `queued`. Les ressources du pod se règlent par `EXECUTOR_CPU_LIMIT`, `EXECUTOR_MEMORY_LIMIT` et `EXECUTOR_STORAGE_LIMIT`.

Harnais (`Harness`, `libs/core/src/domain/execution/harness.rs`) : `claude-code` (défaut), `codex`, `antigravity`, `mistral-vibe`. Chaque harnais a ses modèles, et une image dédiée sauf Claude Code (`EXECUTOR_IMAGE`, `EXECUTOR_CODEX_IMAGE`, `EXECUTOR_ANTIGRAVITY_IMAGE`, `EXECUTOR_MISTRAL_VIBE_IMAGE`). `deploy/executor/harness.sh` isole ce qui change d'un harnais à l'autre.

Modes (`ExecutionMode`) :

| Mode | Effet |
|---|---|
| `change` | L'agent modifie le clone, le script commite et pousse la branche `matos/<12 derniers hex de l'id du run>`, le worker ouvre une pull request en brouillon. |
| `audit` | Lecture seule : rien n'est poussé, le conteneur émet un rapport (`REPORT_MAX_BYTES`, vérifié par somme SHA-256). Un plan écrit par l'agent devient une approbation `repository_change` (§8) ; l'appliquer lance un run `change`. |

Autres mécanismes du conteneur :

- Garde de poussée (`PushGuard`, `libs/core/src/domain/execution/guard.rs`, `deploy/executor/guard.sh`) : chemins refusés par défaut (`.github/workflows/`, `deploy/`, `.env*`, clés, `.matos.toml`...), `allow_paths` et plafonds de fichiers et de lignes réglés par le `.matos.toml` du dépôt, recherche de secrets. Le `[commands]` du `.matos.toml` (`setup`, `test`, `lint`) remplace la devinette de l'agent : voir la spec de l'exécuteur. Après formatage, un fichier bloqué empêche tout push (marqueur `guard_blocked`).
- Marqueurs : le conteneur écrit des lignes `{"type":"matos",...}` (cloné, poussé, rapport, qualité, instantané) que le worker distingue des lignes du harnais.
- Dépôts : `.matos.toml` peut déclarer des compagnons en lecture seule ; au lancement, jusqu'à 4 dépôts supplémentaires modifiables (`extra_repositories`), tous dans `repository_grants` de l'agent. Chaque dépôt modifié reçoit la même branche et sa propre pull request ; si la garde en bloque un, rien n'est poussé. Une `RepositoryTarget` par dépôt, voir la spec multi-dépôts.
- Contexte d'issues : un run d'audit reçoit les issues GitHub du dépôt dans un `Secret` monté en lecture seule, et peut rendre un tri (`triage.json`).
- Identité Git : le membre qui a lancé le run (jeton personnel, sinon autorisation GitHub App), sinon l'App ; décision prise par le worker dans `task_grants.git_identity`. Le run n'échoue jamais pour ça.
- Instantanés (`checkpoint.sh`) : après chaque écriture de l'agent, l'arbre est figé sous `refs/matos/checkpoints/<n>` sans toucher à HEAD ni à l'index, puis sort par marqueurs, est réassemblé par le worker et rangé dans `execution_checkpoints` (diff plafonné par étape et par exécution). `GET /api/v1/runs/{run_id}/checkpoints` et `.../{seq}` les servent. Hook par étape pour Claude Code, un instantané par tour pour Codex, un seul instantané final pour Antigravity et Mistral Vibe. Aucun instantané ne sort par git.
- Notes sur le diff (`diff_notes`) : un membre annote une ligne ou une plage du diff d'une étape ; la note reste un brouillon visible de lui seul. `POST /api/v1/cards/{card_id}/diff-notes/send` envoie tous ses brouillons en un seul commentaire de la carte, chaque note ancrée à son fichier et ses lignes, et les passe à `sent` dans la même transaction ; l'agent repart ensuite par le même chemin qu'une réponse du Composer (subventions, budget, approbations). Une note envoyée reste affichée sur les lignes correspondantes des diffs suivants jusqu'à ce qu'un membre la marque résolue. Action PDP `card.comment` ; un agent n'en écrit pas.
- Fin du run : le worker révoque le jeton de tâche, vérifie que la branche existe au SHA annoncé, ouvre la pull request (jamais deux fois : l'URL est écrite dans le step avant toute reprise) et écrit le commentaire final sur la carte (`comment_card_as_executor`). Une exécution reprise se rattache au Job existant ; elle ne lance jamais un second Job.

Les tokens et coûts du flux du harnais sont indicatifs ; le coût qui compte pour les budgets est celui que mesure le proxy (§9).

## 7. Proxy de sortie

Spec : `docs/specs/2026-10-claude-code-executor.md` (invariants 3 à 6), `docs/specs/2026-12-gouvernance-et-routage.md` (PR 2 et 3). Code : `apps/egress-proxy/src`.

Seul point de sortie réseau du conteneur. Il remplace le jeton de tâche par la vraie clé ou le vrai jeton, et filtre ce qui passe. Il ne décide rien d'autre : son autorisateur est `DenyAll` (§3).

| Module | Rôle |
|---|---|
| `auth.rs` | Accepte un jeton de tâche seulement pour une exécution `running` et non expirée (`task_grants`), révoqué à la fin du run. |
| `anthropic.rs`, `openai.rs`, `google.rs`, `mistral.rs` | Valident la requête au modèle de l'exécution : routes et méthodes autorisées, modèle de la grant, plafonds de sortie et de taille, pas d'outils ni de sources que le fournisseur irait chercher lui-même. Les octets validés sont relayés tels quels. |
| `git.rs`, `pktline.rs` | Clone et fetch du dépôt de l'exécution et de ses compagnons (lecture seule) ; push seulement vers `refs/heads/<branche de la grant>` des dépôts modifiables, jamais de suppression de ref. `check_push` lit les commandes `git-receive-pack`. |
| `registry.rs` | Registres de paquets en `GET`/`HEAD`, hôtes amont fixes (crates, npm, chaîne d'outils Rust). |
| `credentials.rs` | Port vers Postgres : grants, clés de fournisseur, réservations. Le rôle SQL `matos_egress_proxy` n'a que des droits ciblés. |
| `failover.rs` | Plusieurs clés par fournisseur (organisation ou membre), stratégie `priority` ou `round_robin`. Une clé refusée ou limitée est mise en pause (60 s par défaut, 15 min pour un refus) et le proxy passe à la suivante ; la clé utilisée est enregistrée avec l'étape. |
| `budget.rs`, `usage.rs` | Réservation avant l'appel et règlement avec l'usage lu dans la réponse (§9). |

Le proxy sert plusieurs fournisseurs (`ProviderKind` : Anthropic, Mistral, OpenAI, Google, compatible OpenAI) selon le harnais.

## 8. Approbations

Spec : `docs/specs/2026-12-gouvernance-et-routage.md` (PR 4). Code : `libs/core/src/domain/approval`, `libs/handlers-approvals`, `apps/worker/src/approvals.rs`.

Un agent qui veut écrire sans autorisation laisse une `Approval` en attente au lieu d'agir. Types (`ApprovalKind`) : `tool_call`, `agent_action`, `repository_change` (plan d'un run d'audit), `issue_proposal`. Un humain décide (`POST /api/v1/approvals/{approval_id}/decide`) ; approuver relance le run avec une autorisation pour cet appel exact, ou applique le plan (`OnApprove` : `resume_run`, `apply_plan`, `record_only`).

- Expiration : une approbation en attente passe `expired` après 7 jours ; un balayage du worker (toutes les 60 s) le fait et émet `ApprovalDecided`.
- Pré-approbation (`ApprovalEnvelope`, `GET`/`POST /api/v1/approval-envelopes`, `DELETE /api/v1/approval-envelopes/{envelope_id}`) : accord d'avance pour les écritures d'un agent, limité à une liste d'outils (`ToolPattern`), un nombre d'appels (1 à 100) et 24 h au plus (`EnvelopeLimits`). Un appel couvert laisse une approbation `approved` décidée par `envelope:<id>`. Un membre n'en crée que pour ses propres runs ; un admin pour tous.
- Plafond d'autonomie (`Autonomy`, dans la configuration de l'agent) : `read_only` (aucune écriture), `ask` (jamais de `allow_writes` ; chaque écriture passe par une approbation) ou `auto` (défaut). Appliqué par les politiques Cedar de `deploy/ferriskey/authz/` sur `card.execute` et `agent.run`.
- Écart connu : l'Exécutant ne crée que des plans, pas d'approbations d'outil ; l'avis d'un second modèle sur une approbation est reporté.

## 9. Budgets

Spec : `docs/specs/2026-12-gouvernance-et-routage.md` (PR 3). Code : `libs/core/src/domain/budget`, `apps/egress-proxy/src/budget.rs`, `apps/worker/src/budgets.rs`, `libs/handlers-audit/src/budgets.rs`.

Un budget (`Budget`, table `budgets`) est mensuel, en centimes, avec trois portées : l'organisation, un agent ou un membre (`member_subject`, une seule portée par ligne). La dépense d'un mois vaut `run_steps.cost_micros` plus les réservations ouvertes, calculée par une seule fonction SQL (`budget_spend`).

```
appel au modèle
  → réservation (estimation : octets/4 jetons d'entrée + plafond de sortie)
      trigger SECURITY DEFINER, verrou consultatif par organisation
      refusée : 402 du proxy, aucun appel au fournisseur, run Paused
  → appel
  → règlement : coût réel lu dans la réponse (usage.rs) remplace l'estimation
  → fin d'étape : réservations restantes libérées avec le coût de l'étape
```

- Réservation avant chaque appel : celle du proxy (Exécutant) et celle du worker (pipelines et tâches d'agent, dans `Failover::attempt`). Une réservation refusée est enregistrée `refused` (`budget_reservations`), pas levée en erreur.
- Règlement : le proxy lit l'usage de la réponse (flux ou document) et remplace l'estimation par le coût réel (`actual_micros`). Si le règlement échoue, l'estimation reste retenue.
- Prix par modèle : table `model_prices`, réglable par `PATCH /api/v1/models/price`, lue par `PriceBook`. Un modèle sans prix est estimé et facturé au prix le plus cher connu, jamais à 0 ; l'étape porte `price_estimated`.
- Alertes : une par budget, par mois et par niveau (80 % et 100 %), dans la boîte des admins (`budget_alerts`, balayage toutes les 60 s).
- Dépassement : à 100 % le run passe `Paused` (`RunStatus::Paused`). Une dérogation d'admin (`POST /api/v1/budgets/{budget_id}/overrides`, `BudgetOverride`, valable jusqu'à la fin du mois) le relance à l'étape arrêtée.
- Sans budget configuré, toute réservation est accordée.

## 10. Routines

Pas de spec dédiée. Code : `libs/core/src/domain/routine`, `libs/handlers-routines`, `apps/worker/src/scheduler.rs`. Tables `routines`, `routine_triggers`, `routine_runs`.

Une routine (`Routine`) est un travail récurrent d'un agent : chaque passage crée une carte assignée à l'agent et lance son run, au nom du créateur de la routine. Elle a un prompt, un agent, un projet optionnel, un modèle de titre (`{nom} · {date}` par défaut), un fuseau et `allow_writes`.

- Déclencheurs (`TriggerKind`) : `Planning` (`Schedule`, dont une expression cron à cinq champs) ou `Webhook` (jeton, seul son hachage est gardé ; appel sur `/hooks/routines/{token}`, 60 par minute au plus, rotation par `.../rotate-token`).
- Si un passage tombe alors qu'une carte précédente est ouverte (`IfOpen`) : `skip`, `queue` ou `always`. Si des passages ont été manqués (`IfMissed`) : `skip`, `run_once` ou `run_all`.
- `RoutineScheduler` (worker) se réveille toutes les 30 s, réclame les déclencheurs échus en `FOR UPDATE SKIP LOCKED` et les replanifie dans la même transaction : plusieurs workers ne lancent jamais un passage deux fois.
- Un passage (`RoutineRun`) a une origine (`planning`, `manual`, `webhook`) et un statut (`pending`, `queued`, `created`, `skipped`, `failed`). `POST /api/v1/routines/{routine_id}/launch` en lance un à la main.
- Les budgets et le plafond d'autonomie (§8, §9) s'appliquent aux runs d'une routine comme aux autres.

## 11. Chantiers

Spec : `docs/specs/2026-11-espaces-de-travail.md`. Code : `libs/core/src/domain/worksite`, `libs/handlers-cards/src/worksites.rs`.

Un chantier est une carte confiée à l'Exécutant, avec le run qui la traite. Il n'y a pas d'entité de plus : la page Chantiers de la console garde un projet courant, mémorisé côté navigateur.

- `POST /api/v1/projects/{project_id}/worksites` lance un lot depuis un prompt libre (une carte) ou depuis des issues GitHub (une carte par issue, liée par la table `worksite_issues`). Un lot de N issues crée N cartes et N runs dans une seule transaction.
- Une issue ne devient une carte qu'une fois (409 `issue_already_imported`) ; les issues sont lues avec le jeton d'installation limité au dépôt choisi (permission `issues`).
- Seul un humain lance un chantier, depuis un dialogue qui couvre le dépôt choisi et la liste affichée. Le dépôt doit être autorisé par l'installation GitHub.
- Le parallélisme n'a pas de limite par projet : au-delà de `EXECUTOR_CONCURRENCY`, les runs restent `queued`.

## 12. Flux : carte → exécution → pull request

```
Carte « À faire »
  │  clic humain (POST /api/v1/cards/{id}/executions)
  ▼
API : PDP card.execute (plafond d'autonomie), une exécution active par carte,
      carte → « En cours », Run(Queued) + outbox, dans une transaction
  │  Iggy → worker
  ▼
Worker : réclame le run (FOR UPDATE SKIP LOCKED, EXECUTOR_CONCURRENCY)
  │  choisit l'identité Git, rafraîchit les jetons
  │  crée la TaskGrant + le jeton de tâche (hachage en base)
  │  lance le Job (runner-kube) : Secret de tâche, Secret de contexte
  ▼
Pod executor : clone par le proxy, branche matos/<id>
  │  harnais (claude-code | codex | antigravity | mistral-vibe)
  │    chaque appel modèle → proxy : validation, bascule de clé,
  │                          réservation de budget, règlement (402 si refusé → Paused)
  │    instantané après chaque écriture
  │  garde de poussée, formatage, lint, commit, push par le proxy
  │  marqueurs {"type":"matos",...} sur la sortie
  ▼
Worker : lit les logs, ToolCalls et coût du step, révoque le jeton de tâche
  │  vérifie refs/heads/<branche> au SHA annoncé
  │  ouvre la pull request en brouillon (membre, sinon GitHub App)
  │  commentaire final sur la carte (comment_card_as_executor)
  ▼
Run Succeeded → événements Iggy → WebSocket → console (timeline, diff par étape)
```

En mode `audit`, le flux s'arrête avant le push : le rapport (et un éventuel plan, soumis à approbation) remplace la pull request.

## 13. Observabilité

- `telemetry` exporte les **spans** en OTLP/gRPC quand `OTLP_ENDPOINT` est défini ; les logs restent sur stderr. Jaeger (A6) n'accepte que des traces. Métriques et logs OTLP arriveront avec un collecteur, si le besoin apparaît : les coûts viennent de DataFusion, pas de métriques OTel.
- Une seule trace par run, de l'API au MCP en passant par le worker : le `traceparent` voyage dans l'enveloppe Iggy, puis dans l'en-tête HTTP des appels MCP (vérifié : 45 spans sur 3 services pour un run réel).
- Spans selon les conventions GenAI : `gen_ai.operation.name`, `gen_ai.request.model`, `gen_ai.usage.input_tokens`, `gen_ai.usage.output_tokens`, `gen_ai.tool.name`. Le `trace_id` voyage dans l'enveloppe Iggy, si bien qu'un run forme une seule trace de l'API au MCP.
- La console lit :
  - **runs en cours, timeline, agents actifs** depuis Postgres (`runs`, `steps`, `pdp_decisions`), en direct via WebSocket ;
  - **coûts par run, agent et utilisateur** depuis `analytics` (DataFusion sur Parquet). Le coût = tokens × prix par modèle, défini en config.
  - **coûts par projet, agent, tâche et utilisateur** sur une période depuis Postgres (`run_steps` joint aux runs, cartes et projets), pas depuis le Parquet.
- Dev local : collecteur OTel + un backend de traces (A6).

## 14. Dev local

`docker-compose.yml` : `postgres:17`, `apache/iggy:0.9.0`, FerrisKey (API + migrations + console, figés sur un build de `main`), `ollama`, `jaeger`. Ports dans la plage 4000–4199 pour ne pas entrer en conflit avec mestier et FerrisKey en local (voir `README.md`).

`scripts/bootstrap-ferriskey.sh` (Terraform + API admin) crée le realm de démo, les clients `matos-console`, `matos-cli`, `matos-api`, `matos-mcp`, un client par agent, la ressource API et les policies d'échange.

Iggy 0.9 sous Docker Desktop : `IGGY_SHARDING_CPU_ALLOCATION=1`, sinon le serveur échoue à fixer la mémoire des shards sur un nœud NUMA.

## 15. Décisions d'architecture

Ces choix ne sont couverts par aucun des repos de référence. Chacun a été présenté avec deux options ; la recommandation a été retenue, sauf mention contraire dans la colonne de droite.

| # | Décision | Option 1 | Option 2 | Reco |
|---|---|---|---|---|
| A1 | Postgres → Iggy | **Outbox** : événement écrit dans la transaction, un relais publie dans Iggy | Publication directe dans Iggy après le commit | 1 : reprend la règle mestier « un événement existe si et seulement si sa transaction a commité ». Aucun événement n'est perdu si le process meurt entre le commit et la publication. |
| A2 | Jeton délégué pour un run asynchrone | **En place (option chiffrée, choix du 2026-10-16)** : au dépôt, l'API échange le jeton de l'utilisateur contre un jeton adressé à l'agent, le chiffre en AES-256-GCM (`DELEGATION_KEY`, données associées `run_id/agent`) dans `run_delegations`, dans la même transaction que le run ; le worker le déchiffre, l'agent l'échange contre un jeton délégué pour le MCP ; la ligne est détruite à la fin du run. | — | Provisoire jusqu'au grant de délégation FerrisKey (`docs/ferriskey-needs.md`, besoin 2). Limite connue : chaque jeton reste borné par la session de l'utilisateur (besoin 5). |
| A3 | Hébergement du MCP Kanban | **Binaire séparé** `apps/mcp-kanban` | Routes montées dans `apps/api` | 1 : audience distincte et surface réduite, comme `mestier/apps/mcp-server`. |
| A4 | Embeddings pour LanceDB | **Même endpoint OpenAI-compatible** (`/v1/embeddings`) | Modèle local in-process (`fastembed`) | 1 : aucune nouvelle dépendance, un seul endpoint à opérer. |
| A5 | Stockage Parquet | **S3-compatible** (RustFS en dev, comme les deux repos) | Volume local | 1 : déjà présent dans la stack Ferrislabs, et adapté à Kubernetes. |
| A6 | Backend de traces en dev | **SigNoz** (comme mestier) | Jaeger seul | 2 pour le MVP : un seul conteneur, et la console Matos affiche elle-même coûts et timeline. |
| A7 | Provisioning des clients agents | **Seed déclaratif** (script au démarrage du compose) | Provisioning par l'API admin FerrisKey à la création de l'org | 1 pour le MVP, 2 plus tard. |
| A8 | LLM en dev | **Ollama** (API OpenAI-compatible) | vLLM en CPU | 1 : plus simple sur un poste de dev. |
| A9 | PDP AuthZEN FerrisKey : le endpoint HTTP est seulement spécifié (`docs/design/authz/07-http-authzen.md`), et ni `main` ni `origin/main` ne l'exposent. | Attendre le endpoint FerrisKey | Adapter `AuthzenAuthorizer` derrière le même port (un moteur local temporaire a existé, supprimé depuis) | 2. Besoin transmis dans `docs/ferriskey-needs.md` Besoin 1. |
| A10 | Client MCP de l'agent Rédacteur | **Outils Rig maison** appelant le serveur avec le client `rmcp` 3.5.1 | `rig-rmcp` (tire `rmcp` 2.x) | 1 : une seule version de `rmcp` dans le workspace. |
| A11 | Doublons dans la zone grise de similarité (0,65–0,75) | **Juge LLM** « même tâche ? », raison conservée | Seuil abaissé à 0,70 + embeddings symétriques | 1 : un doublon visible vaut mieux qu'une tâche perdue ; le juge tranche ce que le score ne sépare pas. |

A5 en pratique : le jeu Parquet est sur un volume local (dev, et PVC dans le chart) ; une URI `s3://` est refusée explicitement tant que l'accès S3 n'est pas branché.
