# syntax=docker/dockerfile:1.7

FROM lukemathwalker/cargo-chef:0.1.78-rust-1.100.1-bookworm AS chef
ARG TARGETARCH
ARG SCCACHE_VERSION=v0.21.0
WORKDIR /usr/local/src/matos
ENV SQLX_OFFLINE=true
RUN apt-get update \
    && apt-get install -y --no-install-recommends protobuf-compiler libprotobuf-dev \
    && rm -rf /var/lib/apt/lists/*
RUN case "${TARGETARCH}" in \
        amd64) arch=x86_64 sha=178e37c0b0d48f8f95f72b6ea9e1f2c1327be93822dc98de36d25c851dc65c80 ;; \
        arm64) arch=aarch64 sha=3665b29aa28a6bf40eb13cbc559a0597822d3cf6c868015de1dacd8372266918 ;; \
        *) echo "unsupported architecture: ${TARGETARCH}" >&2; exit 1 ;; \
    esac \
    && name="sccache-${SCCACHE_VERSION}-${arch}-unknown-linux-musl" \
    && curl -fsSL -o /tmp/sccache.tar.gz "https://github.com/mozilla/sccache/releases/download/${SCCACHE_VERSION}/${name}.tar.gz" \
    && echo "${sha}  /tmp/sccache.tar.gz" | sha256sum -c - \
    && tar -xzf /tmp/sccache.tar.gz -C /tmp \
    && install -m 0755 "/tmp/${name}/sccache" /usr/local/bin/sccache \
    && rm -rf /tmp/sccache.tar.gz "/tmp/${name}"
ENV RUSTC_WRAPPER=sccache \
    SCCACHE_DIR=/var/cache/sccache \
    CARGO_INCREMENTAL=0

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS cook
COPY --from=planner /usr/local/src/matos/recipe.json recipe.json
RUN --mount=type=cache,id=matos-sccache,target=/var/cache/sccache \
    cargo chef cook --release --locked --recipe-path recipe.json

FROM cook AS build
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY .sqlx .sqlx
COPY libs libs
COPY migrations migrations
COPY apps/api apps/api
COPY apps/egress-proxy apps/egress-proxy
COPY apps/exporter apps/exporter
COPY apps/mcp-kanban apps/mcp-kanban
COPY apps/worker apps/worker
RUN --mount=type=cache,id=matos-sccache,target=/var/cache/sccache \
    cargo build --release --locked \
        -p matos-api -p matos-worker -p matos-exporter -p matos-mcp-kanban -p matos-egress-proxy

FROM rust:1.100.0-bookworm AS build-sqlx
RUN cargo install sqlx-cli --version 0.8.6 --no-default-features --features rustls,postgres --locked

FROM gcr.io/distroless/cc-debian12:nonroot@sha256:9dac0a79194e45a7da0158a9c6da57b217585af0786db3845d1f0ec1a0dd182f AS runtime
USER 65532:65532
WORKDIR /

FROM runtime AS api
COPY --from=build /usr/local/src/matos/target/release/matos-api /usr/local/bin/matos-api
EXPOSE 4100
ENTRYPOINT ["/usr/local/bin/matos-api"]

FROM runtime AS worker
COPY --from=build /usr/local/src/matos/target/release/matos-worker /usr/local/bin/matos-worker
ENTRYPOINT ["/usr/local/bin/matos-worker"]

FROM runtime AS exporter
COPY --from=build /usr/local/src/matos/target/release/matos-exporter /usr/local/bin/matos-exporter
ENTRYPOINT ["/usr/local/bin/matos-exporter"]

FROM runtime AS mcp-kanban
COPY --from=build /usr/local/src/matos/target/release/matos-mcp-kanban /usr/local/bin/matos-mcp-kanban
EXPOSE 4101
ENTRYPOINT ["/usr/local/bin/matos-mcp-kanban"]

FROM runtime AS egress-proxy
COPY --from=build /usr/local/src/matos/target/release/matos-egress-proxy /usr/local/bin/matos-egress-proxy
EXPOSE 4130
ENTRYPOINT ["/usr/local/bin/matos-egress-proxy"]

FROM runtime AS migrations
COPY --from=build-sqlx /usr/local/cargo/bin/sqlx /usr/local/bin/sqlx
COPY migrations /migrations
ENTRYPOINT ["/usr/local/bin/sqlx", "migrate", "run", "--source", "/migrations"]

FROM node:26-alpine AS build-console
WORKDIR /app
RUN npm install -g pnpm@9.15.0
COPY apps/console/package.json apps/console/pnpm-lock.yaml ./
RUN pnpm install --frozen-lockfile
COPY apps/console ./
RUN pnpm build

FROM nginxinc/nginx-unprivileged:1.31-alpine@sha256:b5047b9b76845eac124358373c6852377c52e4b05834a47647e955dd91cb8f1e AS console
COPY --chmod=0644 apps/console/nginx.conf /tmp/nginx.conf
USER root
RUN sed 's/listen 80;/listen 8080;/' /tmp/nginx.conf > /etc/nginx/conf.d/default.conf \
    && rm /tmp/nginx.conf \
    && chown -R 101:101 /usr/share/nginx/html
USER 101
COPY --from=build-console --chown=101:101 /app/dist/client /usr/local/src/matos
COPY --chmod=0755 apps/console/docker-entrypoint.sh /docker-entrypoint-app.sh
EXPOSE 8080
ENTRYPOINT ["/docker-entrypoint-app.sh"]
CMD ["nginx", "-g", "daemon off;"]
