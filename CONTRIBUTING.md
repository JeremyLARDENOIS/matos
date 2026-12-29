# Contributing

## Setup

Prerequisites: Docker, Rust 1.97.1 (pinned in `rust-toolchain.toml`), `protoc`, `sqlx-cli` 0.8.6, Node with corepack (pnpm 9.15), Terraform and `jq`.

```bash
cp .env.example .env
docker compose up -d
sqlx migrate run --source migrations
./scripts/bootstrap-ferriskey.sh
```

The README ("Démarrer en local") covers the rest: Ollama models, the `.env` values printed by the bootstrap script, and how to run each service. Documentation under `docs/` is in French. Issues, pull requests and commit messages are in English.

## Checks

Run these before opening a pull request. CI runs the same commands.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked --lib --bins
```

Integration tests need the Postgres and Iggy containers from `docker compose up -d`, with migrations applied:

```bash
cargo test --workspace --locked --tests -- --test-threads=1
```

If you change a `sqlx` query, refresh the offline data and commit `.sqlx`:

```bash
cargo sqlx prepare --workspace -- --all-targets
```

Console, from `apps/console` (Node 24 in CI):

```bash
pnpm install --frozen-lockfile
pnpm check
pnpm exec tsc --noEmit
pnpm test
pnpm build
```

## Branches and commits

Branch from `main` as `feature/<issue>-<slug>`, for example `feature/128-contributing`.

Commit format:

```
<type>(<scope>): <imperative lowercase verb> <rest>
```

Types: `feat`, `fix`, `refactor`, `chore`, `docs`, `test`, `perf`, `ci`. The scope is optional for changes that span the repository. Example: `fix(console): propose the templates while the Généraliste is the only agent`.

## Pull requests

- One concern per pull request. Link the issue with `Closes #N`.
- Add or update tests with the change. Write the failing test first.
- Pull requests are squash-merged, so the title must follow the commit format.
- Conventions for the code live in `docs/CONVENTIONS.md`.

## Security

Do not report vulnerabilities in public issues. See `SECURITY.md`.
