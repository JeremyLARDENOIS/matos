# Matos

[Français](README.md)

Open source platform for orchestrating AI agents, written in Rust and designed for Kubernetes.

First use case: you drop in the transcript of a meeting, a chain of agents extracts the action items and proposes them as cards on a Kanban board. A human approves each card before it enters the board.

Three pillars:

- Durable orchestration: each run is a state machine in Postgres. Its steps are validated one by one and resumed after a crash.
- Identity: humans and agents go through [FerrisKey](https://github.com/ferriskey/ferriskey). An agent acts with a delegated token (RFC 8693, `act` claim), and every write is decided by an authorization policy and then audited.
- Observability: one OpenTelemetry trace per run, from the API to the MCP server (GenAI conventions). The console shows a timeline per run, and tokens and costs per agent, user, model and day.

The README and the documents in `docs/` are in French. This page covers what Matos does, how to run it locally and where to start contributing.

## Architecture

```
console ──POST transcript──▶ api ──outbox──▶ Iggy ──▶ worker
                                                        │ 1. Extraction    (LLM: actions + exact quotes)
                                                        │ 2. Deduplication (LanceDB + LLM judge in the grey zone)
                                                        │ 3. Drafting      (agent, delegated token)
                                                        ▼
                                              mcp-kanban ──▶ "Proposed" cards ──▶ human approval
```

Services live in `apps/`:

- `api`: HTTP API, outbox, authorization.
- `worker`: outbox relay, orchestrator, card indexer.
- `mcp-kanban`: MCP server that exposes the Kanban board to agents.
- `exporter`: writes run events to Parquet for the Agents page.
- `egress-proxy`: the only way out for executor pods.
- `console`: the web UI.

The executor runs an agent CLI in a Kubernetes Job. Its images are built from `deploy/executor/Dockerfile`: `executor` (Claude Code), `executor-codex`, `executor-antigravity` and `executor-mistral-vibe`.

- A card always quotes the exact passage of the transcript it comes from. The quote is checked character by character: an invented quote is rejected.
- Agents act through tools: the Kanban MCP server, MCP connectors, the Odoo and n8n integrations, and the executor. An agent can never move a card out of "Proposed": only a human can.
- An action already on the board does not create a new card: the existing card gets a comment.

Details are in [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) (French).

## Status

End-to-end MVP on a local stack, with a 7 billion parameter model (`qwen2.5:7b-instruct`) on Ollama. Known limits:

- Extraction quality depends heavily on the model: on the evaluation set (`libs/runtime-rig/eval`), recall is 82%.
- A delegation is still bounded by the user's FerrisKey session, until FerrisKey offers a durable delegation grant.

## Run it locally

Requirements: Docker, Rust 1.97.1 (`rust-toolchain.toml`), `protoc`, `sqlx-cli` 0.8.6, Node 24+ with corepack (pnpm 9.15), Terraform and `jq`.

```bash
cp .env.example .env
docker compose up -d
docker compose exec ollama ollama pull qwen2.5:7b-instruct   # ~4.7 GB
docker compose exec ollama ollama pull bge-m3                # ~1.2 GB, embeddings
sqlx migrate run --source migrations
./scripts/bootstrap-ferriskey.sh   # realm, clients, exchange policies, demo organization
```

The bootstrap script prints `EXCHANGE_CLIENT_SECRET` and `AGENT_CREDENTIALS` without writing them. Copy them into `.env`, together with a `DELEGATION_KEY` (`openssl rand -base64 32`, the same for the API and the worker). Then start each service in its own terminal:

```bash
cargo run -p matos-api
cargo run -p matos-mcp-kanban
cargo run -p matos-worker     # outbox relay, orchestrator, card indexer
cargo run -p matos-exporter   # run events to Parquet (Agents page); ANALYTICS_URI accepts a local folder or s3://bucket/prefix (S3_* variables)
cd apps/console && cp .env.example .env && corepack pnpm install && corepack pnpm dev
```

Open http://localhost:4080, click "Sign up" to create an account, then sign in. On the local stack, self-registration is the only way to get an account: FerrisKey has no admin API to set a password.

Under Docker Desktop, Ollama runs on CPU: expect one to two minutes per step. A native Ollama (GPU) is much faster: point `LLM_BASE_URL` at it.

| Service | URL |
|---|---|
| Console | http://localhost:4080 |
| API (+ `/docs`, `/api-docs/openapi.json`) | http://localhost:4100 |
| MCP Kanban (`/mcp`, `/.well-known/oauth-protected-resource`) | http://localhost:4101 |
| FerrisKey API / console | http://localhost:4110 / http://localhost:4111 |
| Iggy TCP / HTTP | localhost:4190 / http://localhost:4191 |
| Postgres | localhost:5442 |
| Ollama (OpenAI-compatible `/v1`) | http://localhost:4120 |
| Jaeger (UI / OTLP gRPC) | http://localhost:16686 / localhost:4327 |

The executor is optional. To try it, install [kind](https://kind.sigs.k8s.io) and `kubectl`, then run `./scripts/kind-up.sh`. It creates the `matos` cluster and the `matos-tasks` namespace, builds the `matos-executor:dev` image and loads it into kind. The GitHub App setup is described in the French README.

## Check your changes

```bash
cargo fmt --all --check
SQLX_OFFLINE=true cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace     # Postgres and Iggy tests are skipped without DATABASE_URL / IGGY_ADDRESS

cd apps/console && corepack pnpm check && corepack pnpm test && corepack pnpm build
```

CI also runs the Postgres and Iggy tests against a dedicated test database. The exact commands are in the "Vérifier" section of [`README.md`](README.md).

## Where to start contributing

- Pick an issue labeled `good first issue`.
- Read [`CONTRIBUTING.md`](CONTRIBUTING.md) for the workflow. Branches for agent-made changes are named `change/*`.
- Read [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) for the domain, ports and adapters, flows and identity. It is in French.
- Design specs are in `docs/specs/`, also in French. Code conventions are in [`docs/CONVENTIONS.md`](docs/CONVENTIONS.md).

## License

[Apache-2.0](LICENSE).
