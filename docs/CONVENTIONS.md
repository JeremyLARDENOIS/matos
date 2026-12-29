# Conventions Matos

Chaque règle renvoie à un exemple de ce dépôt. Une règle sans exemple (« — ») reste une cible, pas encore appliquée. Les choix tranchés sont regroupés en fin de document, section **Décisions**.

---

## 1. Workspace Rust

| Règle | Exemple |
|---|---|
| Edition 2024. | `Cargo.toml:49` |
| `apps/` = binaires sans logique métier (assemblent routeur, état, OpenAPI). `libs/` = tout le reste. | `apps/api/src/router.rs`, `libs/core/src/lib.rs` |
| Un seul crate domaine (`core`) découpé en `domain/` → `application/` → `infrastructure/`, un sous-dossier par bounded context dans chaque couche. | `libs/core/src/domain/card/mod.rs`, `libs/core/src/application/card.rs`, `libs/core/src/infrastructure/card/postgres.rs` |
| Handlers HTTP dans des crates `handlers-<zone>`, un fichier par opération. `libs/handlers` porte `AppState` et `ApiError`. | `libs/handlers-cards/src/get_card.rs`, `libs/handlers/src/state.rs`, `libs/handlers/src/errors.rs` |
| Crate `events` : trait `DomainEvent`, enveloppe persistée, catalogue. Il ne dépend pas de `core`. | `libs/events/src/lib.rs`, `libs/events/Cargo.toml` |
| Crate `macros` : `#[transactional]` et `#[repository]`. | `libs/macros/src/lib.rs` |
| Crate `args` : config clap partagée. | `libs/args/src/lib.rs` |
| Ajouter un module = éditer un registre, jamais un `match` (membres du workspace, routeur, tags OpenAPI). | `Cargo.toml:2`, `apps/api/src/router.rs`, `apps/api/src/openapi.rs:559` |

Direction des dépendances : `apps → handlers-* → core → {common, events, auth, authz}`. Le domaine n'importe rien de l'infrastructure.

## 2. Architecture hexagonale

```
libs/core/src/
  domain/<contexte>/      entités, value objects, ports.rs (traits), services purs génériques sur les ports
  application/<contexte>/ use cases = méthodes #[transactional] sur une struct applicative
  infrastructure/<contexte>/postgres/{model.rs, repository.rs}
```

- **Ports** : traits définis dans `domain/<contexte>/ports.rs`. Exemple : `libs/core/src/domain/card/ports.rs:7` (`CardRepository`), `libs/core/src/domain/authorization/ports.rs:6` (`Authorizer`).
- **Services de domaine** : structs génériques sur leurs ports, sans I/O directe. Exemple : `libs/core/src/domain/card/service.rs:68` (`CardService<'a, C, M, T, E, A>`).
- **Couche application** (décision D1) : une struct `MatosUseCase` (`libs/core/src/application/mod.rs:87`). Chaque use case est une méthode `#[transactional(repo1, repo2, authz, emitter)]` : la macro ouvre la transaction, injecte les repositories nommés, puis commit. La méthode instancie le service de domaine avec ces repositories et lui délègue. Aucune règle métier dans cette couche. Exemple : `libs/core/src/application/card.rs:28` (`create_card`).

```rust
impl MatosUseCase {
    #[transactional(run, transcript, authz, emitter)]
    pub async fn submit_transcript(&self, command: SubmitTranscript) -> Result<Run, CoreError> {
        RunService::new(run_repository, transcript_repository, emitter, authz)
            .submit(command)
            .await
    }
}
```

- `acting_as(user_id)` renvoie une vue de la struct applicative dont les événements sont attribués à l'utilisateur. Exemple : —.
- **Handlers** : extraient, vérifient l'appartenance, appellent `state.usecase.<méthode>()`, convertissent en réponse. Forme type : `libs/handlers-cards/src/get_card.rs:15` :

```rust
#[utoipa::path(get, path = "/api/v1/...", tag = super::TAG, responses(...), security(("bearer_auth" = [])))]
pub async fn handler(
    XPath { id }: XPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<XResponse>, ApiError> { ... }
```

- Tout ce qui est request-scoped reste hors de la struct applicative : elle vit longtemps et elle est clonée à chaque requête (voir le commentaire de `libs/core/src/application/mod.rs:86`).

## 3. Async dans les traits

`fn ... -> impl Future<Output = ...> + Send` dans les traits, et `async fn` dans les `impl`.

```rust
pub trait XRepository: Send {
    fn find_by_id(&mut self, id: XId) -> impl Future<Output = Result<Option<X>, CoreError>> + Send;
}
impl<'tx> XRepository for PgXRepository<'tx> {
    async fn find_by_id(&mut self, id: XId) -> Result<Option<X>, CoreError> { ... }
}
```

Exemple : `libs/core/src/domain/card/ports.rs:7` et `libs/core/src/infrastructure/card/postgres.rs:18`. **Règle : pas de `async-trait`.**

## 4. Dispatch

Dispatch statique.
- Services génériques sur leurs ports : `libs/core/src/domain/card/service.rs:68`.
- Alias de type concrets à l'assemblage : `libs/core/src/application/mod.rs:83` (`MatosAuthorizer = AuditedAuthorizer<PolicyEngine>`).
- `dyn` toléré seulement en bordure d'infrastructure quand il n'y a pas d'autre choix : `libs/core/src/infrastructure/authorization/fake_server.rs:26`.

## 5. Erreurs

| Règle | Exemple |
|---|---|
| `thiserror` 2 dans les libs. | `Cargo.toml:87` |
| Un `CoreError` partagé : `NotFound`, `Conflict(String)`, `Forbidden { reason }`, `Database(String)`, `Internal(String)`. | `libs/common/src/lib.rs:7` |
| `ApiError` dans la couche HTTP, `impl IntoResponse`, corps JSON `{ code, message, status, details? }`, `From<CoreError> for ApiError`. | `libs/handlers/src/errors.rs:13`, `libs/handlers/src/errors.rs:125`, `libs/handlers/src/errors.rs:153` |
| Erreurs SQL mappées par une fonction unique (`map_sqlx_error`). | `libs/core/src/infrastructure/postgres/mod.rs:40` |
| `anyhow` **seulement dans les binaires** (`apps/*/src/main.rs` et leurs modules), jamais dans `libs/` : les libs sont 100 % `thiserror` (décision D5). | `apps/api/Cargo.toml`, `apps/api/src/router.rs:1` |

## 6. Conversions et types

- IDs en newtypes, générés par une macro : `id!(CardId)` (`libs/common/src/lib.rs:94`).
- Value objects validés avec un champ privé et `TryFrom<String>` : `libs/core/src/domain/card/mod.rs:84` (`CardTitle`), `libs/core/src/domain/organization/mod.rs:38` (`OrganizationSlug`).
- Lignes DB : struct `*Row` privée côté infrastructure, convertie vers le domaine par `TryFrom<XRow> for X` (D7) : `libs/core/src/infrastructure/organization/postgres/model.rs:15`.
- UUID v7 pour les identifiants ordonnés : `libs/common/src/lib.rs:64` (`Uuid::now_v7`).

## 7. Base de données

| Règle | Exemple |
|---|---|
| sqlx 0.8.6, Postgres, `runtime-tokio`, `tls-rustls`. | `Cargo.toml:86` |
| `query!` / `query_as!` par défaut. Requêtes runtime seulement pour le SQL dynamique (filtres, tris). | `libs/core/src/infrastructure/card/postgres.rs:48` |
| Mode offline : `.sqlx/` versionné, `SQLX_OFFLINE=true` en CI, `cargo sqlx prepare --workspace -- --all-targets` après chaque nouvelle requête. | `.github/workflows/ci.yaml:98` |
| Migrations `YYYYMMDDHHMMSS_snake_name.{up,down}.sql`, réversibles, `down` testé. | `migrations/20261016000001_create_organizations.up.sql`, `migrations/20261016000001_create_organizations.down.sql`, `.github/workflows/ci.yaml:93` |
| Repository = struct `PgXRepository<'tx>` qui emprunte une `SharedTx<'tx>`, annotée `#[repository(domain = X, backend = Postgres)]`. | `libs/core/src/infrastructure/card/postgres.rs:17` |
| `#[transactional(...)]` ouvre la transaction, injecte les repositories nommés, commit. | `libs/macros/src/lib.rs:57`, `libs/core/src/application/card.rs:28` |
| Les événements de domaine sont persistés dans la transaction, avant le commit : un événement existe si et seulement si sa transaction a commité. | `libs/core/src/infrastructure/postgres/mod.rs:11` (`with_tx_emitting`), `libs/core/src/infrastructure/event/emitter.rs` |
| Multi-tenant : chaque requête est filtrée par l'organisation. | `libs/core/src/infrastructure/card/postgres.rs:107` |

## 8. HTTP, auth, authz

- axum 0.8, `axum-extra` `TypedPath` pour les chemins : `Cargo.toml:55`, `libs/handlers-cards/src/get_card.rs:9`.
- utoipa 5, un `#[utoipa::path]` par handler, Scalar, `operation_id` en camelCase : `libs/handlers-cards/src/get_card.rs:15` (`getCard`), `apps/api/src/router.rs:174`.
- Auth : JWT FerrisKey vérifié via les clés JWKS annoncées par `{issuer}/.well-known/openid-configuration`, `jsonwebtoken` 10 avec `aws_lc_rs` : `libs/auth/src/infrastructure/ferriskey.rs`, `Cargo.toml:68`. L'appelant est injecté en `Extension<Caller>` : `libs/handlers/src/auth.rs:21`.
- **FerrisKey n'est pas Keycloak : ne jamais modéliser son API sur celle de Keycloak.** Exemple : —.
- Authz : port de forme AuthZEN (`libs/core/src/domain/authorization/ports.rs:6`), moteur local `PolicyEngine` (`libs/core/src/infrastructure/authorization/engine.rs`), client AuthZEN (`libs/core/src/infrastructure/authorization/authzen.rs`). Matos vise le PDP AuthZEN de FerrisKey.
- MCP : `rmcp` (`#[tool_router]`, `#[tool]`), transport streamable HTTP, challenge `WWW-Authenticate: Bearer` et `resource_metadata` RFC 9728 : `Cargo.toml:81`, `apps/mcp-kanban/src/tools.rs`, `apps/mcp-kanban/src/auth.rs:67`.

## 9. Config et observabilité

- clap 4 `derive` + `env`, dans un crate `args` ; `.env` chargé par `dotenvy` : `Cargo.toml:61`, `libs/args/src/lib.rs`, `apps/api/src/main.rs:81`.
- `tracing` + `tracing-subscriber` (env-filter, json). Traces et métriques exportées en OTLP quand `OTLP_ENDPOINT` est défini, puisque OTel est requis dès le premier jalon : `libs/telemetry/src/lib.rs`, `libs/args/src/lib.rs:377`, `apps/api/src/main.rs:83`.

## 10. Tests

| Niveau | Règle | Exemple |
|---|---|---|
| Unitaire | `mod tests` inline, sur le domaine. Mocks `#[cfg_attr(any(test, feature = "mock"), mockall::automock)]` sur les ports. | `libs/core/src/domain/card/ports.rs:6`, `libs/core/src/domain/card/service.rs:390` |
| Intégration DB | Contre un vrai Postgres, sans testcontainers ni `sqlx::test`. Activation : voir D4. | `libs/core/tests/card_details.rs:26` |
| BDD | cucumber 0.23 ; features `.feature` dans `tests/features*/`, runner `tests/<nom>_bdd/main.rs`. | — |
| Propriétés | proptest. | — |
| Bench | divan (codspeed). | — |

## 11. Lint et format

- rustfmt par défaut (pas de `rustfmt.toml`), clippy configuré par `[workspace.lints]` et `clippy.toml` : `Cargo.toml:148`, `clippy.toml`.
- CI : `cargo fmt --all -- --check` et `cargo clippy --workspace --all-targets --locked -- -D warnings` : `.github/workflows/ci.yaml:43`, `.github/workflows/ci.yaml:45`.
- `unwrap` / `expect` sont interdits (décision D8) : `Cargo.toml:148`.

## 12. CI (GitHub Actions)

`.github/workflows/ci.yaml` :
- toolchain épinglée, `Swatinem/rust-cache` : `rust-toolchain.toml`, `.github/workflows/ci.yaml:31`, `.github/workflows/ci.yaml:38` ;
- jobs en matrice `fmt`, `clippy`, `test` : `.github/workflows/ci.yaml:23` ;
- job `integration` avec un service Postgres, `sqlx-cli 0.8.6`, migrations up/down/up, `--test-threads=1` : `.github/workflows/ci.yaml:50` ;
- job front : `pnpm install --frozen-lockfile`, `pnpm check`, `pnpm test` : `.github/workflows/ci.yaml:120` ;
- build d'images vers `ghcr.io/matos-ai/matos` : `.github/workflows/images.yaml:42`.

Un job `generated-client-is-current` régénère le client OpenAPI du front et échoue s'il y a un diff. Exemple : —.

## 13. Dev local et conteneurs

- `docker-compose` à la racine, `.env` / `.env.example` : `docker-compose.yml`, `.env.example`.
- FerrisKey en local : images `ghcr.io/ferriskey/ferriskey-api` (+ job de migrations) et `ferriskey-webapp` : `docker-compose.yml:46`.
- Dockerfile racine multi-stage : `cargo-chef` (`Dockerfile:3`), `sqlx-cli` (`Dockerfile:49`), runtime distroless en utilisateur non-root (`Dockerfile:52`) ; front buildé en `node:24-alpine` (`Dockerfile:84`), servi par `nginx:1.28-alpine` (`Dockerfile:92`).

## 14. Front

| Sujet | Règle | Exemple |
|---|---|---|
| Base | React 19, TypeScript strict (`noUnusedLocals`, `noUnusedParameters`, `verbatimModuleSyntax`), Vite, pnpm 9.15.0. | `apps/console/package.json:64`, `apps/console/tsconfig.json:16` |
| Données | TanStack Query. Client **généré** par `typed-openapi` depuis l'OpenAPI de l'API (`src/api/api.client.ts`, `api.tanstack.ts`), jamais édité à la main. | `apps/console/package.json:13`, `apps/console/src/api/api.client.ts`, `apps/console/src/api/api.tanstack.ts` |
| Fetch | `src/api/api.fetch.ts` : injecte `Authorization: Bearer`, lève une erreur typée (`status`, `code`, `message`) si la réponse n'est pas 2xx. | `apps/console/src/api/api.fetch.ts:35` |
| Config runtime | `/config.json` servi par nginx, rempli au démarrage du conteneur (`envsubst`) : une image pour tous les environnements. | `apps/console/docker-entrypoint.sh:12` |
| OIDC | `oidc-client-ts` + `react-oidc-context`. `automaticSilentRenew: false`, renouvellement maison sous `navigator.locks` : un seul onglet renouvelle, car FerrisKey fait tourner les refresh tokens et révoque toute la famille en cas de rejeu. `WebStorageStateStore(localStorage)`. Garde d'auth sur le layout authentifié. | `apps/console/src/lib/oidc.ts:24`, `apps/console/src/lib/oidc.ts:32` |
| UI | Tailwind v4 en mode CSS-first (pas de `tailwind.config`), shadcn/ui (Radix, CVA), `lucide-react`, `cn()` = clsx + tailwind-merge, dark mode par classe (`@custom-variant dark`), tokens dans `:root` et `.dark`. | `apps/console/src/styles.css:4`, `apps/console/components.json` |
| Découpage | Chaque page = `feature/` (données, état, effets) + `ui/` (présentationnel : pas de hooks, pas de fetch, tout passe par les props). | `apps/console/src/domain/clients/feature`, `apps/console/src/domain/clients/ui` |
| Nommage | Fichiers en kebab-case, composants en PascalCase, `interface Props`. | `apps/console/src/lib/agent-name.ts` |
| Tests | Vitest, tests colocalisés `*.test.ts(x)`. | `apps/console/src/lib/format.test.ts` |
| CI front | `install --frozen-lockfile`, lint, test, build. | `.github/workflows/ci.yaml:120` |

Les choix front (routing, store, lint, dossiers, tests de composants) sont listés en D9 à D13.

## 15. Git

- Les commits suivent `type(scope): sujet (#PR)` (par exemple `feat(metrics): ...`).
- Matos impose `<type>(<subject>): <verbe><message>`.
- Aucun outil d'IA n'apparaît comme auteur ni co-auteur : pas de ligne `Co-Authored-By`.

---

## Décisions

Toutes validées le 2026-10-16.

| # | Sujet | Décision |
|---|---|---|
| D1 | Couche use-case | ✅ **Tranché** : une struct `MatosUseCase` dont chaque use case est une méthode `#[transactional]`. |
| D2 | Découpage du domaine | Un crate `core` avec `domain/application/infrastructure`. Les adapters lourds (Rig, LanceDB, Iggy, DataFusion) vont dans des crates dédiés : Rig reste confiné et le temps de compilation baisse. |
| D3 | Dépendances | `[workspace.dependencies]`. |
| D4 | Tests DB | Skip si `DATABASE_URL` est absent, échec si `REQUIRE_DATABASE_URL=1` (CI) : un test ignoré par erreur reste visible en CI. |
| D5 | `anyhow` | ✅ **Tranché** : `anyhow` dans les binaires, `thiserror` partout dans les libs. |
| D6 | Préfixe des crates | Préfixe `matos-*` sur les noms de package, chemins de dossier courts (`libs/core`). |
| D7 | Row → domaine | `TryFrom`. |
| D8 | `unwrap` / `expect` | `[workspace.lints.clippy]` : `unwrap_used = "deny"`, `expect_used = "deny"`, avec `allow-unwrap-in-tests` dans `clippy.toml`. |
| D9 | Routing front | TanStack Router basé sur les fichiers (`routes/`, notation à points) : routes typées générées, fichiers de route minces. |
| D10 | État global front | `@tanstack/store` : une dépendance de moins, même famille que le reste. |
| D11 | Lint et format front | Biome : un seul outil, plus rapide. |
| D12 | Dossiers front | `domain/<domaine>/{feature,ui,hooks}` : tout un domaine dans un seul dossier, mieux adapté aux domaines Matos (runs, cartes, agents). |
| D13 | Tests de composants | jsdom + Testing Library. |
| D14 | Toolchain Rust | ✅ Épinglée à `1.97.1` dans `rust-toolchain.toml` (version installée en local). |
