# Chantier : gouvernance et routage des modèles

Statut : réalisée, ouvert le 2026-12-19. Taille L, découpé en cinq PR indépendantes, toutes fusionnées.

Ce fichier est l'artefact d'état du chantier : décisions, découpage, état de chaque PR, contrats figés. Chaque PR y ajoute sa section détaillée avant son code.

## Origine

Comparaison de Matos avec deux harnais d'agents, NOTREcode et T3 Code. Cinq mécanismes sont repris, adaptés au multi-tenant et à Kubernetes :

1. reçus de commande (T3 Code `CommandReceiptStore`) ;
2. plusieurs clés par fournisseur avec bascule (NOTREcode `ai-accounts`, `models`) ;
3. budget vérifié avant chaque appel au modèle (NOTREcode `budgets`) ;
4. pré-approbations bornées, expiration, plafond d'autonomie (T3 `RuntimeRequest`, NOTREcode `approvals`) ;
5. instantané git par étape de l'Exécutant (T3 `CheckpointCaptureService`).

## Décisions

| # | Décision | Retenue | Écartée |
|---|---|---|---|
| G1 | Niveau des clés multiples | Organisation **et** membre : chaque personne enregistre plusieurs clés par fournisseur | Organisation seule |
| G2 | Bascule de clé dans le proxy de l'Exécutant | Dès la PR 2 | Worker seul en v1 |
| G3 | Stratégies de sélection | `priority` et `round-robin` | `most-remaining`, `sticky` : les clés d'API exposent mal leur quota |
| G4 | Budget de l'Exécutant | Le rôle `matos_egress_proxy` reçoit `INSERT`/`UPDATE` sur la seule table `budget_reservations` | Contrôle entre deux étapes seulement |
| G5 | Budget atteint | Nouveau statut de run `Paused`, relancé par une dérogation d'admin | Échec du run |
| G6 | Instantanés de l'Exécutant | Après chaque outil d'écriture (hook Claude Code, événements de tour Codex), sortis par un marqueur du flux | Abandon |
| G7 | Avis d'un second modèle sur les approbations | Reporté | Inclus, désactivé |
| G8 | Expiration d'une approbation en attente | 7 jours par défaut | 24 h, aucune |
| G9 | Reçus de commande : où les écrire | Middleware HTTP après l'authentification, réservation de la clé avant le handler, réponse enregistrée après | Dans la transaction de chaque use case : exact, mais demande de passer la clé à chaque use case |

G9 a une conséquence : si le processus meurt entre l'effet et l'enregistrement de la réponse, le reçu reste « en cours ». Un rejeu reçoit alors 409, jamais un second effet. L'invariant qui compte (pas de double effet) tient.

## Découpage

Une PR par ligne, chacune partant de `main`. Les PR passent l'une après l'autre dans le même checkout.

| PR | Branche | Mission | Dépend de | État |
|---|---|---|---|---|
| 0 | `fix/approval-owner-and-offsets` | Offsets Iggy validés après traitement, doc de la clé de `run_steps` | — | mergée (#79) |
| 1 | `feat/command-receipts` | `Idempotency-Key` sur les requêtes qui modifient | — | mergée (#80) |
| 2 | `feat/provider-key-failover` | Plusieurs clés par fournisseur, sélection, bascule, clé enregistrée par étape | — | mergée (#81) |
| 3 | `feat/per-call-budget` | Estimation et réservation avant chaque appel, alerte, pause, dérogation | PR 2 (handlers du proxy) | mergée (#82) |
| 4 | `feat/approval-envelopes` | Pré-approbations bornées, expiration, plafond d'autonomie Cedar | — | mergée (#91) |
| 5 | `feat/executor-checkpoints` | Instantané git après chaque outil d'écriture, diff par étape | — | mergée (#89) |

Défaut connu repris par la PR 3 : un modèle sans prix connu coûte 0 (`libs/runtime-rig/src/integrator/mod.rs:191`), donc il échappe au budget.

Fausse alerte écartée : une approbation sans run est décidable par tout membre. C'est voulu (`ac12810`) : l'écriture s'exécute alors au nom de qui décide.

---

## PR 1 : reçus de commande

Goal
  Un client qui renvoie la même requête avec le même `Idempotency-Key` obtient la réponse de la première, sans second effet.

Context
  Aucune route ne déduplique aujourd'hui : un client qui réessaie après une coupure crée un second run, un second commentaire ou une seconde exécution. Les gardes existantes (`runs_one_active_execution`, `approvals_pending_tool_call`) ne couvrent que quelques cas. Le bénéficiaire principal est un client d'API : script, intégration, routine externe. La console n'envoie pas encore l'en-tête.

Glossary
  - Reçu (`CommandReceipt`) : trace d'une requête rangée sous une clé, avec l'empreinte de la requête et, une fois traitée, sa réponse.
  - Empreinte (`RequestFingerprint`) : SHA-256 de la méthode, du chemin avec sa query et du corps.

Invariants
  - Une même clé, dans une même portée, ne produit jamais deux effets. [test]
  - Une clé est propre à une portée `(organisation, sujet)` : la clé d'un membre n'interfère jamais avec celle d'un autre. [type : `ReceiptScope`, et test]
  - Une clé vaut 1 à 255 caractères ASCII visibles (0x21 à 0x7E). [type : `IdempotencyKey::try_from`]
  - Une réponse 5xx n'est jamais enregistrée : le reçu est libéré et le client peut réessayer. [test]
  - Sans en-tête, le comportement est inchangé. [test]
  - Un reçu de plus de 24 h ne compte plus. [test sur la fonction pure `decide`]

Out of scope
  - L'envoi de l'en-tête par la console.
  - Les webhooks `/hooks/*` : ils n'ont pas d'identité et ne passent pas par le middleware.
  - Les reçus dans la transaction du use case (voir G9).
  - La documentation de l'en-tête dans chaque opération OpenAPI.

Design
  Domain : `libs/core/src/domain/receipt/` ; `IdempotencyKey`, `RequestFingerprint`, `ReceiptScope`, `StoredResponse`, `ExistingReceipt`, `Claim` ; fonction pure `decide(existing, fingerprint, now) -> Decision`.
  Ports : `ReceiptRepository` dans `domain/receipt/ports.rs`, dispatch statique (type concret `PgReceiptRepository` à l'assemblage, comme les autres repositories).
  Adapters : `libs/core/src/infrastructure/receipt/postgres.rs`, `#[repository(domain = CommandReceipt, backend = Postgres)]`.
  Application : `libs/core/src/application/receipt.rs`, méthodes `#[transactional(receipt)]` sur `MatosUseCase` : `claim_receipt`, `complete_receipt`, `release_receipt`, `purge_receipts`.
  HTTP : `libs/handlers/src/idempotency.rs`, middleware `idempotency` posé par `route_layer` sur le routeur protégé, **à l'intérieur** de l'authentification (il lit l'extension `Caller`).
  Worker : purge horaire des reçus de plus de 24 h.
  Errors : `ApiError` existant ; codes `invalid_idempotency_key` (400), `idempotency_body_too_large` (413), `idempotency_in_progress` (409), `idempotency_key_reused` (422).

Comportement du middleware
  1. Méthode `GET`, `HEAD` ou `OPTIONS`, ou en-tête absent : la requête passe telle quelle.
  2. En-tête invalide : 400 `invalid_idempotency_key`.
  3. Corps lu en entier, plafonné à 1 Mio, sinon 413 `idempotency_body_too_large`.
  4. `claim` :
     - `Started` : le handler s'exécute. Statut ≥ 500 : `release`. Sinon `complete` avec le statut, le `Content-Type` et le corps (un corps de plus de 1 Mio est enregistré vide).
     - `Replay` : la réponse enregistrée est renvoyée, avec l'en-tête `Idempotent-Replayed: true`.
     - `InProgress` : 409 `idempotency_in_progress`.
     - `Reused` : 422 `idempotency_key_reused`.

Acceptance
  @spec-receipts-1  Deux `POST /api/v1/transcripts` avec la même clé et le même corps créent un seul run ; la seconde réponse a le même statut et le même corps, plus `Idempotent-Replayed: true`.
  @spec-receipts-2  Même clé, corps différent : 422 `idempotency_key_reused`, aucun effet.
  @spec-receipts-3  Sans en-tête, deux requêtes identiques créent deux effets.
  @spec-receipts-4  Une requête arrivée pendant que la première avec la même clé s'exécute reçoit 409 `idempotency_in_progress`.
  @spec-receipts-5  Un handler qui répond 500 libère le reçu : la même clé réexécute le handler.
  @spec-receipts-6  La même clé envoyée par deux membres différents donne deux effets.
  @spec-receipts-7  `decide` traite un reçu de plus de 24 h comme absent.
  @spec-receipts-8  Une clé vide, de plus de 255 caractères ou non ASCII reçoit 400 `invalid_idempotency_key`.
  @spec-receipts-9  `purge_receipts(before)` supprime les reçus créés avant `before`, et seulement eux.

Simulation
  Non : la concurrence se résume à une contrainte de clé primaire Postgres, couverte par @spec-receipts-4.

Frozen contracts
```rust
// libs/core/src/domain/receipt/mod.rs
pub const RECEIPT_TTL: chrono::TimeDelta = chrono::TimeDelta::hours(24);
pub const STORED_BODY_MAX_BYTES: usize = 1024 * 1024;

pub struct IdempotencyKey(String);                       // 1..=255, 0x21..=0x7E
impl TryFrom<&str> for IdempotencyKey { type Error = CoreError; }   // CoreError::Invalid
impl IdempotencyKey { pub fn as_str(&self) -> &str; }

pub struct RequestFingerprint([u8; 32]);
impl RequestFingerprint {
    pub fn of(method: &str, path_and_query: &str, body: &[u8]) -> Self;
    pub fn as_bytes(&self) -> &[u8; 32];
    pub fn from_bytes(bytes: [u8; 32]) -> Self;
}

pub struct ReceiptScope { pub organization_id: OrganizationId, pub subject: String }

pub struct StoredResponse { pub status: u16, pub content_type: Option<String>, pub body: Vec<u8> }

pub struct ExistingReceipt {
    pub fingerprint: RequestFingerprint,
    pub response: Option<StoredResponse>,
    pub created_at: DateTime<Utc>,
}

pub enum Decision { Start, Restart, Replay(StoredResponse), InProgress, Reused }
pub fn decide(existing: Option<ExistingReceipt>, fingerprint: &RequestFingerprint, now: DateTime<Utc>) -> Decision;

pub enum Claim { Started, Replay(StoredResponse), InProgress, Reused }

// libs/core/src/domain/receipt/ports.rs
#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait ReceiptRepository: Send {
    fn claim(&mut self, scope: &ReceiptScope, key: &IdempotencyKey, fingerprint: &RequestFingerprint, now: DateTime<Utc>)
        -> impl Future<Output = Result<Claim, CoreError>> + Send;
    fn complete(&mut self, scope: &ReceiptScope, key: &IdempotencyKey, response: &StoredResponse, now: DateTime<Utc>)
        -> impl Future<Output = Result<(), CoreError>> + Send;
    fn release(&mut self, scope: &ReceiptScope, key: &IdempotencyKey)
        -> impl Future<Output = Result<(), CoreError>> + Send;
    fn purge(&mut self, before: DateTime<Utc>) -> impl Future<Output = Result<u64, CoreError>> + Send;
}
```

```sql
-- migrations/20261219000001_command_receipts.up.sql
CREATE TABLE command_receipts (
    organization_id UUID NOT NULL REFERENCES organizations (id) ON DELETE CASCADE,
    subject TEXT NOT NULL,
    idempotency_key TEXT NOT NULL,
    fingerprint BYTEA NOT NULL,
    status SMALLINT,
    content_type TEXT,
    body BYTEA,
    created_at TIMESTAMPTZ NOT NULL,
    completed_at TIMESTAMPTZ,
    PRIMARY KEY (organization_id, subject, idempotency_key)
);
CREATE INDEX command_receipts_created_at ON command_receipts (created_at);
```

Risks / open questions
  - Le corps est lu en entier avant le handler, et seulement quand l'en-tête est présent. Un envoi de pièce jointe avec une clé est plafonné à 1 Mio (413). Responsable : PR 1, à revoir si un client en a besoin.
  - La table croît avec l'usage, bornée par la purge horaire.

Verify (exit)
```bash
cargo fmt --all --check
SQLX_OFFLINE=true cargo clippy --workspace --all-targets -- -D warnings
SQLX_OFFLINE=true cargo test --workspace --lib --bins
DATABASE_URL=postgres://matos:matos@localhost:5442/matos_test REQUIRE_DATABASE_URL=1 \
  SQLX_OFFLINE=true cargo test -p matos-core -p matos-handlers -p matos-handlers-runs --tests -- --test-threads=1
```

Amended: 2026-12-19, à l'implémentation.
  - Le marqueur de repository s'appelle `Receipt` : `#[transactional(receipt)]` dérive son nom du paramètre.
  - 400 et 413 passent par une variante `ApiError::Coded { status, code, message }` : `BadRequest` répond 422.
  - Un flux `text/event-stream` passe sans être mis en mémoire ; le reçu garde son statut et un corps vide.
  - Si la réponse ne peut pas être lue ou enregistrée après le handler, le reçu reste en cours : un rejeu reçoit 409, jamais un second effet.

---

## PR 2 : plusieurs clés par fournisseur, avec bascule

Goal
  Un membre ou un admin enregistre plusieurs clés par fournisseur ; un appel au modèle qui se heurte à une limite de débit, une surcharge ou une clé refusée repart aussitôt sur la clé suivante, et la clé utilisée est connue.

Context
  `provider_credentials` a pour clé primaire `(organization_id, kind)` et `user_provider_credentials` `(organization_id, subject, kind)` : une seule clé par fournisseur et par portée. Le worker réessaie une étape 3 fois sur la même clé (`retry_transient`, `libs/core/src/application/pipeline.rs:342`). Le proxy de sortie relaie la première réponse, 429 compris (`apps/egress-proxy/src/forward.rs:78`). `http_failure` range 429 et 529 dans `CoreError::Internal`, sans les distinguer (`libs/runtime-rig/src/anthropic.rs:262`).

Glossary
  - Clé (`ProviderKey`) : un secret d'un fournisseur dans une portée (organisation ou membre), avec un libellé, une priorité, un état actif et une pause éventuelle.
  - Pause (`cooldown_until`) : instant avant lequel une clé n'est plus choisie, après un refus du fournisseur.
  - Candidats : liste ordonnée des clés utilisables pour un appel.

Invariants
  - Les candidats d'un membre passent avant ceux de l'organisation, pour un même fournisseur. [test]
  - Une clé désactivée ou en pause n'est jamais candidate, sauf si toutes le sont : on essaie alors celle dont la pause finit le plus tôt. [test]
  - La bascule n'a lieu qu'avant toute sortie du modèle : le proxy ne bascule jamais une réponse déjà relayée. [test]
  - Une clé est tentée au plus une fois par tentative d'étape. [test]
  - Un secret n'apparaît jamais dans une réponse d'API, un log ou un span. [test, comme aujourd'hui]
  - `priority` est un entier de 0 à 100. [type : `KeyPriority::try_from`]

Out of scope
  - Une chaîne de modèles de repli par rôle.
  - Les stratégies `most-remaining` et `sticky` (G3).
  - L'enregistrement en base de la clé utilisée par l'Exécutant : le proxy n'écrit pas dans `run_steps`. Il la met dans un attribut de span.
  - Un nouveau chiffrement des clés existantes.

Design
  Domain : `libs/core/src/domain/provider/` gagne `ProviderKeyId`, `KeyPriority`, `KeyScope`, `RoutingStrategy`, `ProviderKey`, `KeySummary`, la fonction pure `candidates`. `ProviderAccess` porte l'identifiant de sa clé. `ModelTarget` porte les candidats de repli.
  Erreur : `CoreError` gagne `Unavailable { reason, retry_after }` ; HTTP 503. `retry_transient` le traite comme `Internal` une fois les candidats épuisés.
  Worker : la boucle d'une étape prend `target.access`, puis chaque `fallback`, tant que l'erreur est `Unavailable` ; elle met la clé en pause (`Retry-After`, sinon 60 s ; 401 ou 403 : 15 min) et enregistre la clé retenue et les clés écartées sur `run_steps`.
  Proxy : `Credentials::executor_keys` renvoie les candidats ; le handler renvoie le corps déjà lu à la clé suivante sur 401, 403, 429, 500, 502, 503, 504 ou 529, avant de relayer quoi que ce soit ; les pauses vivent en mémoire du proxy, qui lit aussi `cooldown_until` en base.
  Chiffrement : l'association des données reste `{org}/{kind}` et `user/{org}/{subject}/{kind}`. Échanger deux clés d'un même fournisseur dans une même portée n'apporte rien à un attaquant, et aucun secret existant n'a besoin d'être rechiffré.
  Préférences d'un membre : `default_model` et `is_default` décrivent un fournisseur, plus une clé. Ils partent dans `user_provider_preferences`.

API (remplace les routes par fournisseur ; la console est le seul client)
  | Méthode | Chemin | Action PDP |
  |---|---|---|
  | GET | `/api/v1/providers` (fournisseurs, clés sans secret, stratégie) | `provider.read` |
  | POST | `/api/v1/providers/{kind}/keys` | `provider.manage` |
  | PATCH | `/api/v1/providers/keys/{key_id}` (libellé, priorité, actif) | `provider.manage` |
  | DELETE | `/api/v1/providers/keys/{key_id}` | `provider.manage` |
  | POST | `/api/v1/providers/keys/{key_id}/test` | `provider.manage` |
  | PUT | `/api/v1/providers/{kind}/routing` | `provider.manage` |
  | GET, POST, PATCH, DELETE, POST test, PUT routing | les mêmes sous `/api/v1/me/providers…` | `user_provider.manage` |
  | PUT | `/api/v1/me/providers/{kind}/preferences` (`default_model`, `is_default`) | `user_provider.manage` |

Acceptance
  @spec-keys-1  Un admin ajoute deux clés Anthropic ; `GET /api/v1/providers` les montre avec leur aperçu, jamais le secret.
  @spec-keys-2  Un membre ajoute deux clés Anthropic sous `/api/v1/me/providers` ; un autre membre ne les voit pas.
  @spec-keys-3  `candidates` en `priority` : membre avant organisation, priorité croissante, clés désactivées et en pause exclues.
  @spec-keys-4  `candidates` en `round_robin` : à priorité égale, la clé utilisée le moins récemment passe en premier.
  @spec-keys-5  Toutes les clés en pause : `candidates` rend celle dont la pause finit le plus tôt.
  @spec-keys-6  Worker : le fournisseur répond 429 avec `Retry-After: 30` à la première clé et 200 à la seconde ; l'étape réussit, `run_steps` enregistre la seconde clé et `[{ key_id: première, reason: "rate_limited" }]`, la première est en pause 30 s.
  @spec-keys-7  Worker : toutes les clés répondent 529 ; l'étape échoue en transitoire, puis la reprise de `retry_transient` recommence la liste.
  @spec-keys-8  Proxy : 429 sur la première clé, 200 sur la seconde ; l'Exécutant reçoit 200 et le fournisseur a vu les deux clés, dans l'ordre.
  @spec-keys-9  Proxy : une réponse 200 déjà commencée n'est jamais rejouée ; un 400 n'entraîne aucune bascule.
  @spec-keys-10 Les clés existantes survivent à la migration : chacune devient une clé de priorité 0, active, et un run lancé après la migration l'utilise.
  @spec-keys-11 La console liste les clés par fournisseur, en ajoute, en désactive, en supprime, change leur priorité et la stratégie, côté organisation et côté membre.

Frozen contracts
```rust
// libs/common/src/lib.rs, nouvelle variante de CoreError
#[error("unavailable: {reason}")]
Unavailable { reason: UnavailableReason, retry_after: Option<std::time::Duration> },

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnavailableReason { RateLimited, Overloaded, Unauthorized, Upstream }
// as_str: "rate_limited" | "overloaded" | "unauthorized" | "upstream" ; Display = as_str

// libs/common : id!(ProviderKeyId)

// libs/core/src/domain/provider/mod.rs
pub struct KeyPriority(u8);                                   // 0..=100
impl TryFrom<i64> for KeyPriority { type Error = CoreError; }
pub enum KeyScope { Organization, Member { subject: String } }
pub enum RoutingStrategy { Priority, RoundRobin }             // as_str: "priority" | "round_robin"
pub struct ProviderKey {
    pub id: ProviderKeyId,
    pub organization_id: OrganizationId,
    pub scope: KeyScope,
    pub kind: ProviderKind,
    pub label: String,
    pub secret: SecretToken,
    pub base_url: Option<String>,
    pub preview: String,
    pub priority: KeyPriority,
    pub enabled: bool,
    pub cooldown_until: Option<DateTime<Utc>>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub created_by: String,
    pub updated_at: DateTime<Utc>,
}
pub struct KeySummary { /* ProviderKey sans secret */ }
pub struct ProviderAccess {                                   // champ ajouté
    pub key: Option<ProviderKeyId>,                           // None : endpoint par défaut du worker
    pub kind: ProviderKind,
    pub secret: SecretToken,
    pub base_url: Option<String>,
}
pub struct ModelTarget {                                      // champ ajouté
    pub model: ModelRef,
    pub access: Option<ProviderAccess>,
    pub fallbacks: Vec<ProviderAccess>,
}
pub struct SkippedKey { pub key: ProviderKeyId, pub reason: UnavailableReason }
pub fn candidates(
    member: Vec<ProviderKey>, member_strategy: RoutingStrategy,
    organization: Vec<ProviderKey>, organization_strategy: RoutingStrategy,
    now: DateTime<Utc>,
) -> Vec<ProviderAccess>;

// libs/core/src/domain/provider/ports.rs
pub trait ProviderKeyRepository: Send {
    fn list(&mut self, organization_id: OrganizationId, scope: &KeyScope, kind: Option<ProviderKind>)
        -> impl Future<Output = Result<Vec<ProviderKey>, CoreError>> + Send;
    fn find(&mut self, organization_id: OrganizationId, id: ProviderKeyId)
        -> impl Future<Output = Result<Option<ProviderKey>, CoreError>> + Send;
    fn insert(&mut self, key: &ProviderKey) -> impl Future<Output = Result<(), CoreError>> + Send;
    fn update(&mut self, key: &ProviderKey) -> impl Future<Output = Result<(), CoreError>> + Send;
    fn delete(&mut self, organization_id: OrganizationId, id: ProviderKeyId)
        -> impl Future<Output = Result<bool, CoreError>> + Send;
    fn strategy(&mut self, organization_id: OrganizationId, scope: &KeyScope, kind: ProviderKind)
        -> impl Future<Output = Result<RoutingStrategy, CoreError>> + Send;
    fn set_strategy(&mut self, organization_id: OrganizationId, scope: &KeyScope, kind: ProviderKind, strategy: RoutingStrategy)
        -> impl Future<Output = Result<(), CoreError>> + Send;
    fn cool_down(&mut self, organization_id: OrganizationId, id: ProviderKeyId, until: DateTime<Utc>)
        -> impl Future<Output = Result<(), CoreError>> + Send;
    fn mark_used(&mut self, organization_id: OrganizationId, id: ProviderKeyId, at: DateTime<Utc>)
        -> impl Future<Output = Result<(), CoreError>> + Send;
}

// apps/egress-proxy/src/credentials.rs : remplace executor_key
fn executor_keys(&self, provider: ProviderKind, organization_id: OrganizationId, initiated_by: Option<&str>)
    -> impl Future<Output = Result<Vec<(ProviderKeyId, SecretToken)>, CredentialsError>> + Send;
```

```sql
-- migrations/20261219000002_provider_keys.up.sql (esquisse, détail laissé à l'implémentation)
-- provider_credentials et user_provider_credentials : id UUID PK (gen_random_uuid() pour l'existant),
--   label TEXT NOT NULL DEFAULT '', priority SMALLINT NOT NULL DEFAULT 0 CHECK (priority BETWEEN 0 AND 100),
--   enabled BOOLEAN NOT NULL DEFAULT true, cooldown_until TIMESTAMPTZ, last_used_at TIMESTAMPTZ ;
--   index (organization_id, kind) et (organization_id, subject, kind).
-- user_provider_preferences (organization_id, subject, kind, default_model, is_default), PK (organization_id, subject, kind),
--   un seul is_default par (organization_id, subject) ; rempli depuis user_provider_credentials, colonnes retirées ensuite.
-- provider_routing (organization_id, subject NULL, kind, strategy CHECK IN ('priority','round_robin')),
--   unicité sur (organization_id, kind) WHERE subject IS NULL et sur (organization_id, subject, kind) WHERE subject IS NOT NULL.
-- run_steps : provider_key_id UUID NULL, skipped_keys JSONB NULL.
```

Workstreams
  | # | Mission | Dépend de | Fichiers possédés | État |
  |---|---|---|---|---|
  | 2ab | Domaine, migration, repositories, use cases, `candidates`, routes HTTP | — | `libs/common`, `libs/core/src/{domain,infrastructure,application}/{provider,user_provider}*`, `libs/handlers-providers/**`, migration ; retouches de compilation ailleurs (champs ajoutés aux littéraux) | mergée (#81) |
  | 2c | Classement des erreurs, bascule dans le worker, `run_steps` | 2ab | `libs/runtime-rig/**`, `libs/core/src/application/{pipeline,agent_task_pipeline}.rs`, `libs/core/src/domain/run/**` | mergée (#165) |
  | 2d | Bascule dans le proxy | 2ab | `apps/egress-proxy/**` | mergée (#165) |
  | 2e | Console | 2ab (client régénéré) | `apps/console/src/**` hors `api/` | mergée (#81) |
  2a et 2b sont fusionnés : retirer les use cases par fournisseur casse `handlers-providers` entre les deux. 2c et 2d tournent en parallèle sur un seul dossier `target/` (disque limité). Fichiers gardés par l'orchestrateur après 2ab : `migrations/`, les `mod.rs` de `libs/core`, `Cargo.toml`, `apps/api/src/router.rs`, `apps/api/src/openapi.rs`. Régénérés à l'intégration : `.sqlx/`, `Cargo.lock`, `apps/console/src/api/api.client.ts`.

  Contrats d'application figés pour 2c et 2d (livrés par 2ab) :
```rust
impl MatosUseCase {
    /// Candidats d'un appel au modèle : clés du membre puis de l'organisation, déjà ordonnées.
    pub async fn model_target(&self, organization_id: OrganizationId, initiated_by: Option<&str>, model: ModelRef)
        -> Result<ModelTarget, CoreError>;
    /// Remplace executor_access : candidats de l'Exécutant pour un fournisseur.
    pub async fn executor_keys(&self, organization_id: OrganizationId, initiated_by: Option<&str>, kind: ProviderKind)
        -> Result<Vec<ProviderAccess>, CoreError>;
    pub async fn cool_down_key(&self, organization_id: OrganizationId, key: ProviderKeyId, until: DateTime<Utc>)
        -> Result<(), CoreError>;
    pub async fn mark_key_used(&self, organization_id: OrganizationId, key: ProviderKeyId, at: DateTime<Utc>)
        -> Result<(), CoreError>;
}
```

Risks / open questions
  - Les routes par fournisseur disparaissent : un script qui les appelle casse. La console est mise à jour dans la même PR.
  - Le proxy ne partage pas ses pauses entre réplicas : chaque réplica réapprend un 429. Acceptable, c'est une optimisation.

Verify (exit)
```bash
cargo fmt --all --check
SQLX_OFFLINE=true cargo clippy --workspace --all-targets -- -D warnings
SQLX_OFFLINE=true cargo test --workspace --lib --bins
DATABASE_URL=postgres://matos:matos@localhost:5442/matos_test REQUIRE_DATABASE_URL=1 \
  SQLX_OFFLINE=true cargo test -p matos-core -p matos-handlers-providers -p matos-egress-proxy -p matos-runtime-rig --tests -- --test-threads=1
cd apps/console && corepack pnpm check && corepack pnpm test && corepack pnpm build
```

---

## PR 3 : budget vérifié avant chaque appel

Goal
  Aucun appel au modèle ne part si son coût estimé dépasse le budget du mois ; à 80 % les admins sont prévenus dans leur boîte, à 100 % le run passe `Paused`, et une dérogation d'admin le relance.

Context
  Le budget (`budgets`, mensuel, organisation ou agent, en centimes) n'est contrôlé qu'au lancement d'un run (`application/agent_run.rs:354`, `delegation.rs:102`) : un run lancé à 99 % dépense sans limite. La dépense se calcule à la lecture depuis `run_steps.cost_micros` (`infrastructure/audit/budget.rs:119`). Le proxy de l'Exécutant ne lit ni l'usage ni le coût et n'a aucun droit d'écriture (`deploy/postgres/egress-proxy-role.sql`). Un modèle sans prix connu coûte 0 (`runtime-rig/src/integrator/mod.rs:191`, `Pricing::default()` dans `domain/run/step.rs`), et `OpenAiCompatible` n'a aucun prix (`runtime-rig/src/prices.rs:79`).

Glossary
  - Réservation (`BudgetReservation`) : le coût estimé d'un appel, retenu avant l'appel et compté dans la dépense tant que l'étape qui l'a fait n'est pas enregistrée.
  - Estimation : `ceil(octets de la requête / 4)` jetons d'entrée au prix d'entrée, plus le plafond de sortie de la requête (`max_tokens`, sinon 16 000) au prix de sortie.
  - Dérogation (`BudgetOverride`) : un montant que l'admin ajoute au plafond d'un budget jusqu'à la fin du mois, avec un motif.

Invariants
  - La dépense d'un mois vaut `run_steps.cost_micros` du mois plus les réservations ouvertes ; une seule fonction SQL `budget_spend(org, agent, month)` la calcule, pour le trigger comme pour `PgBudgetRepository::spend`. [test]
  - Deux réservations concurrentes ne dépassent jamais ensemble le plafond : le trigger prend `pg_advisory_xact_lock` sur l'organisation. [test concurrent]
  - Le rôle `matos_egress_proxy` reçoit `INSERT`/`UPDATE` sur `budget_reservations` et rien d'autre (G4) ; le contrôle vit dans un trigger `SECURITY DEFINER` qui lit `budgets`, `budget_overrides` et la dépense. [test : le rôle ne lit pas `budgets`]
  - Une réservation refusée est enregistrée `refused`, jamais levée en erreur, pour que le worker sache pourquoi le run s'est arrêté. [test]
  - Un modèle sans prix est estimé et facturé au prix le plus cher connu de la table, jamais 0 ; l'étape porte `price_estimated = true`. [test unitaire sur `price_of`]
  - Une seule alerte par budget, par mois et par niveau (80, 100). [contrainte unique]
  - Un run `Paused` ne reprend que par une dérogation qui couvre son budget, ou s'annule. [`transition`, test]

Out of scope
  - Le budget par membre et le budget par appel fixé à la main.
  - Lire l'usage réel dans les réponses du proxy : la réservation de l'Exécutant reste ouverte jusqu'à la fin de l'exécution.
  - Un prix par modèle saisi dans la console.

Design
  Migration `budget_reservations (id, organization_id, agent_id NULL, run_id, seq NULL, estimate_micros, status reserved|refused|released, created_at, released_at)`, `budget_overrides (id, budget_id, extra_cents, reason, granted_by, expires_at)`, `budget_alerts (budget_id, month, level)` clé unique, `runs.status` accepte `paused`, `runs.paused_reason`, `run_steps.price_estimated`. Fonctions `budget_spend` et `budget_reserve_check()` (trigger `BEFORE INSERT`, `SECURITY DEFINER`, `SET search_path`) : l'agent vient de `agent_tasks.run_id`, le plafond est celui du budget plus ses dérogations actives, et la ligne passe `refused` si la dépense plus l'estimation le dépasse.
  Domain : `domain/budget/` gagne `BudgetReservation`, `ReservationStatus`, `BudgetOverride`, `estimate(price, request_bytes, max_output_tokens)` ; `RunStatus::Paused` avec `pause` et `resume` dans `domain/run/mod.rs`.
  Worker : chaque appel de `Failover::attempt` (pipeline et tâche d'agent) réserve avant l'appel ; un refus rend `CoreError::BudgetSpent`, que le pipeline traduit en `Paused` au lieu de `Failed`. `finish_step` libère les réservations `(run_id, seq)` dans la même transaction que le coût de l'étape. Un balayage libère les réservations de plus de 2 h dont le run est terminé, et crée les alertes : événement `BudgetAlerted`, projeté dans la boîte des admins (nouveau `InboxKind::Budget`). À la fin d'une exécution, un run qui a une réservation `refused` passe `Paused`, et ses réservations sont libérées.
  Proxy : avant de relayer, `INSERT … RETURNING status` avec le `run_id` et l'organisation du `task_grant` ; si `refused`, réponse 402 au format d'erreur du fournisseur, sans appel en amont.
  Prix : `price_of` renvoie `(Price, estimated: bool)` ; sans entrée, le prix le plus cher de la table.
  HTTP : `POST /api/v1/budgets/{id}/overrides` (`extra_cents`, `reason`), action PDP `budget.manage` déjà réservée aux admins ; la dérogation relance les runs `Paused` pour ce budget (événement `RunResumed`, repris par l'orchestrateur, les étapes déjà faites sont restaurées). `GET /api/v1/budgets` montre les réservations ouvertes et les dérogations.
  Console : badge « En pause : budget atteint » sur un run ; sur la page Budgets, bouton admin « Accorder une dérogation » ; l'alerte dans la boîte renvoie vers la page Budgets.

Acceptance
  @spec-budget-1  Budget d'organisation de 1 $, 0,99 $ dépensés : un appel estimé à 0,02 $ est refusé, aucun appel ne part vers le fournisseur, le run passe `Paused` avec `paused_reason = budget`.
  @spec-budget-2  Deux réservations concurrentes de 0,60 $ sur un budget de 1 $ vide : une seule est `reserved`.
  @spec-budget-3  Une étape enregistrée libère ses réservations : la dépense compte son coût réel une fois, pas l'estimation.
  @spec-budget-4  Le franchissement de 80 % crée une seule alerte dans la boîte de chaque admin, même après plusieurs appels.
  @spec-budget-5  Une dérogation de 1 $ relance le run en pause, qui reprend à l'étape arrêtée et finit `Succeeded`.
  @spec-budget-6  Un membre non admin qui demande une dérogation reçoit 403, et la décision est auditée.
  @spec-budget-7  Le proxy répond 402 sans appel en amont quand la réservation est refusée ; l'exécution finit et le run passe `Paused`.
  @spec-budget-8  Un modèle absent de la table est estimé au prix le plus cher, et son étape porte `price_estimated = true`.
  @spec-budget-9  Avec le rôle `matos_egress_proxy`, `SELECT` sur `budgets` est refusé et `INSERT` sur `budget_reservations` passe.
  @spec-budget-10 Sans budget configuré, une réservation est toujours `reserved`.

Simulation
  Non : la concurrence se réduit à un verrou consultatif Postgres, couvert par @spec-budget-2.

Risks / open questions
  - L'estimation de l'Exécutant cumule les plafonds de sortie de chaque appel jusqu'à la fin de l'exécution : un long run peut être mis en pause avant d'avoir vraiment atteint le plafond. Mieux vaut trop tôt que trop tard.
  - Le trigger ajoute une somme sur `run_steps` du mois à chaque appel ; l'index `(organization_id, started_at)` existe. À mesurer si un mois dépasse 100 000 étapes.

Verify (exit)
```bash
cargo fmt --all --check
SQLX_OFFLINE=true cargo clippy --workspace --all-targets -- -D warnings
SQLX_OFFLINE=true cargo test --workspace --lib --bins
DATABASE_URL=postgres://matos:matos@localhost:5442/matos_test REQUIRE_DATABASE_URL=1 \
  SQLX_OFFLINE=true cargo test -p matos-core -p matos-handlers -p matos-egress-proxy -p matos-runtime-rig -p matos-worker --tests -- --test-threads=1
cd apps/console && corepack pnpm check && corepack pnpm test && corepack pnpm build
```

---

## PR 4 : pré-approbations, expiration, plafond d'autonomie

Goal
  Un membre pré-approuve, pour une durée et un nombre d'appels bornés, les écritures d'un agent sur ses runs ; une approbation en attente expire ; un admin plafonne l'autonomie de chaque agent, et la politique Cedar applique ce plafond.

Context
  Un appel d'outil d'écriture d'un run sans `allow_writes` est refusé et laisse une approbation en attente (`libs/core/src/application/agent_task_pipeline.rs:1010`) ; l'approuver relance un run qui porte une autorisation pour cet appel exact (`spend_grant`, `approval_grants`). Une approbation en attente n'expire jamais. Rien ne limite ce qu'un membre accorde à un agent, à part `card.execute` pour `allow_writes`.

Glossary
  - Pré-approbation (`ApprovalEnvelope`) : accord donné d'avance pour les écritures d'un agent, limité à une liste d'outils, un nombre d'appels et une échéance de 24 h au plus.
  - Plafond d'autonomie (`Autonomy`) : `read_only` (aucune écriture, même approuvée), `ask` (chaque écriture passe par une approbation ou une pré-approbation), `auto` (le run peut recevoir `allow_writes`). Défaut `auto` : le comportement actuel.
  - Effet d'une approbation (`on_approve`) : `resume_run`, `apply_plan` ou `record_only`, calculé pour que la console dise ce que l'approbation déclenchera.

Invariants
  - Une pré-approbation ne couvre jamais plus de `max_calls` appels, même sous appels concurrents. [test : `UPDATE … WHERE used_calls < max_calls RETURNING`]
  - Une pré-approbation dure 24 h au plus et `max_calls` vaut 1 à 100. [type : `EnvelopeLimits::try_new`]
  - Un appel couvert par une pré-approbation laisse une approbation `approved` dont `decided_by` vaut `envelope:<id>`. [test]
  - Un membre ne crée de pré-approbation que pour ses propres runs ; un admin pour tous. [politique Cedar, test de parité]
  - Un agent plafonné à `read_only` n'écrit jamais ; plafonné à `ask`, un run ne reçoit jamais `allow_writes`. [politique Cedar sur `card.execute` et `agent.run`, test de parité]
  - Une approbation en attente depuis plus de 7 jours passe `expired`. [test]

Out of scope
  - L'avis d'un second modèle (G7).
  - Une attente « en direct » d'un run sur une approbation.
  - Les approbations de l'Exécutant (il n'en crée que des plans).

Design
  Domain : `libs/core/src/domain/approval/` gagne `ApprovalEnvelope`, `EnvelopeLimits`, `ToolPattern` (nom exact ou préfixe terminé par `*`), `OnApprove` ; `Approval` gagne `expires_at`. `libs/core/src/domain/crew/` gagne `Autonomy`, lu dans `AgentConfig` (clé `autonomy`, comme `dDepth`).
  Pipeline : à l'endroit de `spend_grant`, si aucune autorisation ne couvre l'appel, le run cherche une pré-approbation active qui couvre l'organisation, l'agent, l'initiateur du run et l'outil ; il la consomme puis appelle l'outil.
  Worker : un balayage marque `expired` les approbations en attente dont `expires_at` est passé, et émet `ApprovalDecided` avec ce statut.
  Autorisation : nouvelles actions `approval.envelope.manage { owned }` et `approval.envelope.read` ; le contexte de `card.execute` et `agent.run` gagne `agent_autonomy` et `allow_writes`. Politiques dans `deploy/ferriskey/authz/policies/`, schéma `schema.cedarschema`, corpus de parité complété à la main, constantes `ACTION_NAMES` et `POLICY_COUNT` mises à jour.
  HTTP : `GET/POST /api/v1/approval-envelopes`, `DELETE /api/v1/approval-envelopes/{id}` (révocation) ; `on_approve` et `expires_at` dans les réponses d'approbation.
  Console : page Validations : pré-approbations actives, création depuis une approbation (« approuver et autoriser les prochains appels de cet outil »), révocation ; effet affiché sur chaque carte d'approbation ; réglage `autonomy` dans la configuration d'un agent (admins).

Acceptance
  @spec-env-1  Un membre crée une pré-approbation (agent A, outil `create_issue`, 2 appels, 1 h) sur ses runs ; les deux appels suivants de A passent, le troisième laisse une approbation en attente.
  @spec-env-2  Deux appels concurrents sur une pré-approbation à 1 appel : un seul passe.
  @spec-env-3  Une pré-approbation échue ou révoquée ne couvre plus rien.
  @spec-env-4  Un membre ne peut pas créer de pré-approbation pour les runs d'un autre membre (403, décision auditée) ; un admin le peut.
  @spec-env-5  `EnvelopeLimits::try_new` refuse 0 ou 101 appels et une échéance au-delà de 24 h.
  @spec-env-6  Une approbation en attente depuis 7 jours et une minute passe `expired` au balayage suivant, et une décision sur elle répond 409.
  @spec-env-7  Agent plafonné à `ask` : `POST /api/v1/cards/{id}/agent-runs` avec `allow_writes: true` répond 403 ; sans `allow_writes`, le run part.
  @spec-env-8  Agent plafonné à `read_only` : une pré-approbation ne couvre pas ses appels et l'approbation d'un de ses appels ne relance rien.
  @spec-env-9  `on_approve` vaut `resume_run` pour un appel d'outil dont la carte et le run existent, `apply_plan` pour un plan, `record_only` sinon.

Simulation
  Non : la concurrence se réduit à une mise à jour conditionnelle Postgres, couverte par @spec-env-2.

Risks / open questions
  - Le corpus de parité n'a pas de générateur : les lignes nouvelles sont écrites à la main. Responsable : PR 4.
  - FerrisKey doit recevoir le nouveau schéma et les politiques (`push.sh`) avant le déploiement, sinon les nouvelles actions sont refusées.

---

## PR 5 : instantanés de l'Exécutant

Goal
  Après une exécution, un membre voit le diff de chaque étape d'écriture de l'agent, pas seulement le diff final.

Context
  `claude -p` mène toute l'exécution en un seul processus, sans événement de fin de tour (`run_agent`, `deploy/executor/entrypoint.sh:164-200`) ; Codex émet `turn.completed`. Avant le push, `repositories.sh` écrase l'historique sur la base (`git reset --soft`), puis pousse un seul commit. Les marqueurs du conteneur (`{"type":"matos",…}`) passent par la sortie standard, lue dans les logs du pod ; un rapport y passe déjà en morceaux base64 avec sa somme SHA-256 (`emit_report`).

Glossary
  - Instantané (`Checkpoint`) : l'arbre de travail figé après une étape d'écriture, rangé sous `refs/matos/checkpoints/<n>` dans le clone du conteneur, sans toucher à HEAD ni à l'index.

Invariants
  - Un instantané ne modifie ni HEAD, ni l'index, ni le commit poussé : il passe par un index temporaire (`GIT_INDEX_FILE`), `git write-tree`, `git commit-tree`, `git update-ref`. [test shell, comme `companions_test.sh`]
  - Le diff d'un instantané est plafonné à 256 Kio et le total d'une exécution à 4 Mio ; au-delà, le diff est marqué tronqué et seules ses statistiques restent. [test]
  - Aucun instantané ne quitte le conteneur par git : ils sortent par les marqueurs, et le proxy continue de refuser toute ref hors de `refs/heads/<branche>`. [test existant sur `pktline::check_push`, inchangé]
  - Un instantané identique au précédent n'est pas enregistré. [test shell]

Out of scope
  - « Approuver jusqu'à l'étape N » et le retour à une étape.
  - Le diff en direct pendant l'exécution : les instantanés sortent à la fin, avant le push.
  - Le diff en direct de Mistral Vibe et d'Antigravity : aucun hook connu (Antigravity 1.5.3, Vibe 3.1.4), ils n'ont qu'un instantané final.

Design
  Conteneur : `deploy/executor/checkpoint.sh snapshot <outil>`, appelé par un hook `PostToolUse` de Claude Code sur `Edit|Write|MultiEdit|NotebookEdit|Bash` (fichier `settings.json` écrit par l'entrypoint dans `/home/executor/.claude/`) et par `notify` de Codex à chaque fin de tour (non prouvé en mode `codex exec`). Claude Code prend un instantané par étape d'écriture ; Codex un par tour quand `notify` se déclenche ; Antigravity et Mistral Vibe un seul, à la fin. Si l'agent n'a laissé aucun instantané, `checkpoint.sh final <harnais>` en prend un, nommé d'après le harnais, sans toucher à HEAD ni à l'index ; un harnais qui en a déjà produit n'en reçoit pas de plus. Après l'agent et avant `publish_stage`, `checkpoint.sh emit` envoie un marqueur `checkpoint` par instantané : numéro, outil, fichiers, lignes ajoutées et retirées, puis le patch en morceaux base64 avec sa somme SHA-256, sur le modèle d'`emit_report`.
  Worker : `TaskMarker` gagne `CheckpointChunk` et `CheckpointEnd` ; les morceaux sont réassemblés, vérifiés, puis rangés dans `execution_checkpoints (run_id, seq, tool, files, insertions, deletions, patch, truncated, sha256, created_at)`, clé `(run_id, seq)`.
  HTTP : `GET /api/v1/runs/{run_id}/checkpoints` (liste sans patch), `GET /api/v1/runs/{run_id}/checkpoints/{seq}` (patch), action PDP `run.read`.
  Console : sur la page d'une tâche, la liste des étapes d'une exécution et le diff de l'étape choisie.

Acceptance
  @spec-ckpt-1  Le hook `PostToolUse` déclenche bien le script dans l'image `matos-executor` (Claude Code 2.1.302) en mode `-p` ; à vérifier en premier, sinon la PR s'arrête et le dit.
  @spec-ckpt-2  Dans un dépôt de test, trois écritures donnent trois refs `refs/matos/checkpoints/1..3` ; HEAD, l'index et `git status` sont inchangés.
  @spec-ckpt-3  Une écriture qui ne change rien ne crée pas d'instantané.
  @spec-ckpt-4  `checkpoint.sh emit` produit des marqueurs que le worker réassemble à l'identique (somme SHA-256 vérifiée) ; un morceau manquant ou une somme fausse écarte l'instantané et le journalise.
  @spec-ckpt-5  Un patch de plus de 256 Kio est rangé tronqué, avec ses statistiques.
  @spec-ckpt-6  `GET /api/v1/runs/{run_id}/checkpoints` liste les étapes d'une exécution de l'organisation et répond 404 pour un run d'une autre organisation.
  @spec-ckpt-7  Codex : chaque fin de tour donne un instantané.

Simulation
  Non : pas de concurrence ; l'ordre des étapes est celui des appels du hook.

Risks / open questions
  - `/workspace` est limité à 4 Gio : les objets des instantanés s'y ajoutent. Les arbres sont partagés entre instantanés, donc le coût suit la taille des changements.
  - Un hook qui échoue ne doit pas bloquer l'agent : le script sort toujours en 0 et journalise son erreur sur la sortie d'erreur.
