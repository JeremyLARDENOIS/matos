# Spec : déclencheurs GitHub des routines

Statut : proposée le 2026-12-21. Taille L, quatre PR. Les décisions marquées **(à confirmer)** sont prises par défaut.

## Objectif

Un événement GitHub (PR ouverte, issue créée, label ajouté, commentaire `/matos`) lance une routine sans que personne ne clique. L'agent reçoit le contexte de l'événement et le résultat revient en commentaire sur l'issue ou la PR, là où l'humain regarde déjà.

## État actuel (vérifié dans le code)

- Une routine (`libs/core/src/domain/routine/mod.rs:36`) porte un agent, un prompt, un projet, une priorité, un gabarit de titre, `if_open`, `if_missed`, `allow_writes`.
- Deux déclencheurs (`TriggerKind`, `mod.rs:170`) :
  - `Planning(Schedule)` ;
  - `Webhook { token_hash, token_hint }` : `POST /hooks/routines/{token}` (`libs/handlers-routines/src/hook.rs`). Le corps est ignoré.
- Un passage (`run_routine_job`, `libs/core/src/application/routine.rs:238`) :
  1. crée une carte au nom du créateur de la routine, avec `repositories: Vec::new()` ;
  2. lance le run de l'agent comme `start_agent_run` ;
  3. enregistre le `RoutineRun` (`created`, `skipped`, `failed`).
- `if_open` regarde la dernière carte de la routine entière (`previous_card_open(routine_id)`).
- Limite : 60 passages webhook par minute et par déclencheur (`HOOKS_PER_MINUTE`).
- Chaque organisation a sa propre GitHub App (`GithubAppCredentials`, `libs/core/src/domain/execution/mod.rs:333`). Le `webhook_secret` est déjà stocké.
- Le manifeste de l'App (`libs/handlers-integrations/src/manifest.rs:33`) :
  - n'a pas de `hook_attributes` : GitHub refuse une URL qu'il ne joint pas, et la console locale doit pouvoir créer son App ;
  - `default_events: []` ;
  - `issues: read`, `pull_requests: write`.
- Le client GitHub (`libs/github/src/client.rs`) ouvre des PR et lit des issues et commentaires. Il ne sait pas commenter.
- Un webhook GitHub existe déjà (#226) : `POST /api/v1/github/webhook` (`libs/handlers-cards/src/github_webhook.rs`).
  - Il vérifie la signature avec un secret global, `GITHUB_WEBHOOK_SECRET`.
  - Il dédoublonne sur `X-GitHub-Delivery` (`github_webhook_deliveries`).
  - Il traite en direct les reviews et les CI en échec des PR que Matos a ouvertes.
  - Il retrouve l'organisation par `installation.id` et ignore le bot de l'App (`sent_by_app`).
- Une App créée par le manifeste sans `hook_attributes` reçoit `webhook_secret: null`, stocké comme chaîne vide.

## Décisions

| # | Décision | Option retenue | Option écartée |
|---|---|---|---|
| G1 | Où vit le déclencheur | **Troisième variante `TriggerKind::Github(GithubTrigger)`** d'une routine. Réutilise carte, run, historique, `allow_writes`, limite par minute | Une entité « agent trigger » séparée, qui dupliquerait les routines |
| G2 | Réception | **Le webhook existant `POST /api/v1/github/webhook`.** La signature est vérifiée avec le `webhook_secret` de l'App (trouvée par `X-GitHub-Hook-Installation-Target-ID`), puis avec `GITHUB_WEBHOOK_SECRET`. Un secret vide ne compte jamais | Un second endpoint ; le polling de l'API (latence, quota) |
| G3 | Traitement | **Asynchrone pour les routines.** Le dédoublonnage existant reste. Une livraison `issues`, `issue_comment` ou `pull_request` est mise en attente avec son payload, et le worker la réclame (`FOR UPDATE SKIP LOCKED`), comme `claim_due`. Les reviews et CI restent traitées en direct | Synchrone dans la requête : GitHub coupe à 10 s et plusieurs routines peuvent correspondre |
| G4 | Événements v1 | **4 types**, un seul par déclencheur : `pull_request_opened` (opened, reopened, ready_for_review), `issue_opened`, `labeled` (issue ou PR), `mention` (issue_comment qui commence par la commande) | Tous les événements GitHub bruts |
| G5 | Filtres | **Dépôts** (vide = tous ceux autorisés à l'agent), **label** (obligatoire pour `labeled`, facultatif sinon), **branche de base** (PR), **ignorer les brouillons** (oui par défaut), **commande** (`/matos` par défaut) | Expressions libres (JSONPath, CEL) |
| G6 | Qui peut déclencher | **`author_association` dans OWNER, MEMBER, COLLABORATOR.** Un contributeur externe ne lance rien. Pour `labeled`, aucune vérification : poser un label demande déjà le droit de trier le dépôt | Tout le monde (coût et injection de prompt sur un dépôt public) |
| G7 | Boucles | **Tout événement dont l'expéditeur est le bot de l'App (`<slug>[bot]`) ou de type `Bot` est ignoré** | Compter sur la limite par minute |
| G8 | `if_open` | **Par sujet** (`owner/repo#numéro`) pour un déclencheur GitHub : une 2ᵉ PR lance un 2ᵉ passage, un 2ᵉ `/matos` sur la même PR suit `if_open`. `queue` agit comme `skip` : un événement ne se rejoue pas plus tard. Le `RoutineRun` porte un `subject` | Par routine : une PR ouverte bloquerait la review des suivantes |
| G9 | Contexte donné à l'agent | **La carte reçoit :** le dépôt dans `repositories` ; un titre avec `{depot}`, `{numero}`, `{titre}` en plus de `{nom}` et `{date}` ; une description = prompt de la routine + bloc « Événement GitHub » (type, URL, auteur, titre, corps tronqué à 4 000 caractères ; le prompt est coupé en premier si l'ensemble dépasse les 10 000 caractères d'une description, labels, branches). Le bloc est marqué comme donnée externe, pas comme instruction | Passer le payload brut |
| G10 | Dépôt non autorisé | **Passage `skipped` avec la raison** si le dépôt n'est pas dans les `repository_grants` de l'agent | Créer la carte sans dépôt |
| G11 | Retour sur GitHub | **Matos commente l'issue ou la PR à la fin du run** : la sortie finale de l'agent tronquée, puis le lien vers la carte. Réglage `reply` du déclencheur, activé par défaut. Un run en échec commente aussi, avec la raison courte | Un outil « commenter » donné à l'agent (moins prévisible, à faire plus tard) ; une review GitHub avec commentaires en ligne |
| G12 | Permissions de l'App | **`issues: write`** (commenter une issue) et événements `issues`, `issue_comment`, `pull_request`. Une installation existante doit accepter la nouvelle permission sur GitHub | Rester en `issues: read` (pas de commentaire sur les issues) |
| G13 | URL publique | **`PUBLIC_API_URL`, déjà présent.** Défini : le manifeste ajoute `hook_attributes` vers `{PUBLIC_API_URL}/api/v1/github/webhook`, les événements de #226 et ceux des routines. Absent : comme aujourd'hui. En local : un tunnel (smee, cloudflared) pointé sur l'API | Un nouveau réglage dédié |

## Glossaire

| Terme | Définition | Synonyme écarté |
|---|---|---|
| Déclencheur GitHub | Déclencheur de routine qui lance un passage sur un événement GitHub filtré. | « agent trigger » (le déclencheur appartient à la routine, pas à l'agent) |
| Livraison | Un appel du webhook GitHub, identifié par `X-GitHub-Delivery`. | « event » (déjà le nom des événements de domaine) |
| Sujet | L'issue ou la PR d'une livraison, écrite `owner/repo#numéro`. | « cible » |
| Commande | Texte en tête d'un commentaire qui déclenche un passage, `/matos` par défaut. | « mention » au sens `@`, que GitHub réserve aux comptes |

## Invariants

- Une livraison dont la signature est absente ou fausse ne crée rien et reçoit 401. [test]
- Un `webhook_secret` vide ne valide jamais une signature. [test : `github_app_webhook_secret` renvoie `None`]
- Une même livraison (`X-GitHub-Delivery`) n'est traitée qu'une fois, même redélivrée. [contrainte unique + test]
- Un événement émis par le bot de l'App ne lance jamais de passage. [test]
- Un passage ne vise jamais un dépôt hors des `repository_grants` de l'agent. [test, la vérification existe déjà dans `start_agent_run`]
- Un déclencheur `labeled` a toujours un label ; un déclencheur `mention` a toujours une commande non vide. [type : `GithubEvent::Labeled { label: LabelName }`, `GithubEvent::Mention { command: Command }`]
- Le contenu de l'événement n'entre dans le prompt que dans le bloc de données délimité. [test]
- Le webhook ne renvoie jamais le secret ni le payload dans ses erreurs. [test]

## Hors périmètre

- Les événements autres que les 4 de G4 (push, CI en échec, release, review soumise).
- Les commentaires en ligne et les reviews GitHub formelles (`APPROVE`, `REQUEST_CHANGES`).
- Un outil « commenter » pour l'agent.
- GitLab, Linear, Jira.
- La mise à jour automatique des permissions et événements d'une App déjà installée (GitHub l'impose à la main).
- Le tunnel local dans k3d (documenté, pas scripté).

## Design

**Domaine** (`libs/core/src/domain/routine/github.rs`)

- `GithubTrigger { event: GithubEvent, repositories: Vec<RepositoryRef>, base_branch: Option<String>, skip_drafts: bool, reply: bool }`.
- `GithubEvent::{PullRequestOpened { label: Option<LabelName> }, IssueOpened { label: Option<LabelName> }, Labeled { label: LabelName }, Mention { command: Command }}`.
- `PendingDelivery { delivery_id, event, installation_id, payload, received_at }`, statuts `handled | pending | ignored | failed`.
- `GithubSignal` : la forme normalisée d'une livraison (sujet, type, auteur, `author_association`, expéditeur, labels, branche de base, brouillon, corps). Parsée une fois depuis le payload.
- `fn matches(trigger: &GithubTrigger, signal: &GithubSignal, bot_login: &str) -> Match` : fonction pure. `Match::{Yes, No(reason)}`.

**Ports**

- `WebhookDeliveryRepository` existant, étendu : `enqueue`, `claim_pending(limit)`, `settle`. Générique statique, comme `RoutineRepository`.
- `RoutineRepository::github_triggers(organization_id)` : les déclencheurs GitHub actifs de l'organisation.
- `RoutineRunRepository::previous_card_open_for(routine_id, subject)`.
- `GithubComments` (dans le port d'exécution GitHub existant) : `comment(installation_id, repository, number, body)`.

**Adapters**

- Postgres : colonnes `payload` et `status` sur `github_webhook_deliveries`, colonnes `github_*` sur `routine_triggers`, `subject` sur `routine_runs`.
- `libs/github` : `POST /repos/{owner}/{repo}/issues/{number}/comments`.
- `libs/handlers-cards` : le webhook existant met en attente les livraisons des routines.
- `apps/worker` : boucle `tick_github_deliveries` à côté de `tick_routines` ; abonné à la fin de run pour G11.

**Erreurs**

- Celles du webhook existant : 401 signature, 404 aucun secret, 400 en-têtes, 413 taille.

## Acceptance (Gherkin)

```gherkin
@spec-ghtrig-1 Scenario: une PR ouverte lance la routine de review
  Given une routine "Review" avec un déclencheur pull_request_opened sur "acme/api"
  And l'agent de la routine a "acme/api" dans ses dépôts
  When GitHub livre pull_request opened #12 par un MEMBER, signature valide
  Then l'API répond 202
  And une carte "Review · acme/api#12" existe avec le dépôt "acme/api"
  And sa description contient le prompt et le bloc « Événement GitHub »
  And le run de l'agent démarre

@spec-ghtrig-2 Scenario: une signature fausse ne crée rien
  When GitHub livre un événement avec une signature fausse
  Then l'API répond 401 et aucune livraison n'est stockée

@spec-ghtrig-3 Scenario: une redélivraison n'est traitée qu'une fois
  Given la livraison "d-1" déjà traitée
  When GitHub relivre "d-1"
  Then l'API répond 202 et aucun nouveau passage n'existe

@spec-ghtrig-4 Scenario: une issue créée par un contributeur externe ne lance rien
  Given un déclencheur issue_opened
  When une issue est ouverte par un auteur CONTRIBUTOR
  Then la livraison est "ignored" avec la raison « auteur non membre »

@spec-ghtrig-5 Scenario: le label déclenche
  Given un déclencheur labeled "matos"
  When le label "matos" est ajouté à l'issue #7 par un COLLABORATOR
  Then un passage est créé pour "acme/api#7"
  When le label "bug" est ajouté
  Then aucun passage n'est créé

@spec-ghtrig-6 Scenario: la commande /matos déclenche, le reste non
  Given un déclencheur mention "/matos"
  When un MEMBER commente "/matos relis la migration" sur la PR #12
  Then un passage est créé et la description contient « relis la migration »
  When un MEMBER commente "merci"
  Then aucun passage n'est créé

@spec-ghtrig-7 Scenario: le bot de l'App ne se déclenche pas lui-même
  When le bot "matos-acme[bot]" commente "/matos" sur la PR #12
  Then la livraison est "ignored"

@spec-ghtrig-8 Scenario: if_open par sujet
  Given un déclencheur pull_request_opened, if_open "skip", la carte de "acme/api#12" ouverte
  When la PR #13 est ouverte
  Then un passage est créé pour #13
  When la PR #12 est rouverte
  Then le passage de #12 est "skipped"

@spec-ghtrig-9 Scenario: un dépôt non autorisé
  Given un déclencheur sans filtre de dépôt, l'agent autorisé sur "acme/api" seulement
  When une PR est ouverte sur "acme/web"
  Then le passage est "skipped" avec la raison « dépôt non autorisé pour l'agent »

@spec-ghtrig-10 Scenario: le résultat revient en commentaire
  Given un passage GitHub sur "acme/api#12" avec reply activé
  When le run de l'agent se termine
  Then Matos commente "acme/api#12" avec la sortie de l'agent et le lien de la carte

@spec-ghtrig-11 Scenario: les brouillons sont ignorés par défaut
  When une PR brouillon est ouverte
  Then aucun passage n'est créé
  When elle passe ready_for_review
  Then un passage est créé

@spec-ghtrig-12 Scenario: le manifeste s'abonne quand l'URL publique existe
  Given PUBLIC_API_URL="https://api.matos.example"
  Then le manifeste a hook_attributes.url "https://api.matos.example/api/v1/github/webhook"
  And les événements check_suite, issue_comment, issues, pull_request, pull_request_review, pull_request_review_comment
  And issues: write
  Given le réglage absent
  Then le manifeste est celui d'aujourd'hui
```

## Simulation

Non. Le traitement est séquentiel par livraison, la concurrence entre workers est réglée par `SKIP LOCKED` comme pour `claim_due`, et l'idempotence par une contrainte unique. Un test Postgres à deux workers sur la même livraison suffit.

## Workstreams (une PR chacun)

| # | Mission | Dépend de | Fichiers |
|---|---|---|---|
| W1 | Réception : signature par le secret de l'App, manifeste abonné (G2, G12, G13) | — | `libs/handlers-cards/src/github_webhook.rs`, `libs/core/src/domain/review_relaunch/signature.rs`, `libs/core/src/application/execution.rs`, `libs/handlers-integrations/src/manifest.rs`, `apps/api/src/main.rs` |
| W2 | Domaine et passage : file d'attente des livraisons (G3), `GithubTrigger`, `matches`, `subject`, contexte de carte, CRUD des déclencheurs dans l'API, boucle du worker | W1 | `libs/core/src/domain/routine/{github.rs,mod.rs,service.rs}`, `libs/core/src/application/routine.rs`, `libs/core/src/infrastructure/routine/postgres.rs`, `libs/handlers-routines/src/triggers.rs`, `apps/worker/src/scheduler.rs` |
| W3 | Retour : commentaire en fin de run (G11) | W2 | `libs/github/src/client.rs`, `libs/core/src/domain/execution/ports.rs`, abonné dans `apps/worker` |
| W4 | Console : formulaire du déclencheur GitHub dans l'éditeur de routine, historique avec le sujet, aide pour l'URL | W2 | `apps/console/src/domain/routines/` |

## Contrats figés

```rust
pub enum GithubEvent {
    PullRequestOpened { label: Option<LabelName> },
    IssueOpened { label: Option<LabelName> },
    Labeled { label: LabelName },
    Mention { command: Command },
}

pub struct GithubTrigger {
    pub event: GithubEvent,
    pub repositories: Vec<RepositoryRef>,
    pub base_branch: Option<String>,
    pub skip_drafts: bool,
    pub reply: bool,
}

pub enum TriggerKind {
    Planning(Schedule),
    Webhook { token_hash: TokenHash, token_hint: String },
    Github(GithubTrigger),
}
```

## Risques et questions ouvertes

- Les Apps déjà installées n'ont ni URL ni événements. L'admin doit les régler sur GitHub. La console affiche la marche à suivre si aucune livraison n'est jamais arrivée. Responsable : W4.
- Injection de prompt par le corps d'une issue. Mitigé par G6 et le bloc délimité, pas supprimé. `allow_writes` reste le garde-fou. Responsable : W2.
- Coût : une organisation active peut ouvrir beaucoup de PR. La limite de 60 par minute et le budget de l'agent s'appliquent. Responsable : W2.

## Verify (exit)

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd apps/console && pnpm lint && pnpm test
```

Amended: 2026-12-21 `main` a déjà un webhook GitHub (#226) : W1 l'étend (secret par App, manifeste abonné via `PUBLIC_API_URL`) au lieu d'en créer un second ; la file d'attente passe dans W2.
Amended: 2026-12-21 W2 : `if_open = queue` vaut `skip` pour un déclencheur GitHub, le corps cité passe à 4 000 caractères (une description de carte en a 10 000), `labeled` ne vérifie pas l'auteur, la file est la table `github_routine_events` et le worker la lit toutes les 5 s.
Amended: 2026-12-21 W3 : le commentaire part au tick GitHub du worker (5 s) quand le run est terminé, ou tout de suite s'il n'a pas démarré ; 3 essais au plus, rien après 7 jours ; il cite le dernier texte de l'agent principal (pas des sous-agents), coupé à 60 000 caractères, et neutralise les `@mentions` ; le jeton demande `issues: write`, puis `pull_requests: write` pour une App plus ancienne (qui ne commente alors que les PR).
Amended: 2026-12-21 W4 : l'API ne dit pas si une livraison est arrivée, donc l'aide pour régler une App déjà installée (URL du webhook, permissions, événements) est toujours là, repliée, dans la carte du déclencheur GitHub ; les dépôts se cochent dans la liste de l'installation (aucun coché : tous les dépôts autorisés) ; le sujet d'un passage renvoie à l'issue ou à la PR sur GitHub.
