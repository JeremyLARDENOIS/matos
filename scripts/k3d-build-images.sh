#!/usr/bin/env bash
# Builds every image the k3d cluster runs, tagged :k3d, and imports them into
# the cluster. The Rust targets share the `cook` stage (cargo-chef), built once.
#
#   --import-only   build nothing, import the images the nodes miss
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CLUSTER="${K3D_CLUSTER:-matos}"
TAG="${IMAGE_TAG:-k3d}"
PREFIX="${IMAGE_PREFIX:-ghcr.io/matos-ai/matos}"
EXECUTOR_IMAGE="${EXECUTOR_IMAGE:-matos-executor:${TAG}}"
CODEX_IMAGE="${CODEX_IMAGE:-matos-executor-codex:${TAG}}"
LOG_DIR="${REPO_ROOT}/.tmp/k3d/build"
RUST_TARGETS=(api worker exporter mcp-kanban egress-proxy)
OTHER_TARGETS=(migrations console)

# Third-party images the cluster runs: imported from the local Docker when present,
# pulled by the nodes otherwise.
THIRD_PARTY=(postgres:17 apache/iggy:0.9.0 ghcr.io/ferriskey/ferriskey-api:0.10.2
    ghcr.io/ferriskey/ferriskey-webapp:0.10.2 rustfs/rustfs:1.0.7 amazon/aws-cli:2.42.7)

own_images() {
    local target
    for target in "${RUST_TARGETS[@]}" "${OTHER_TARGETS[@]}"; do
        echo "${PREFIX}-${target}:${TAG}"
    done
    echo "${EXECUTOR_IMAGE}"
    echo "${CODEX_IMAGE}"
}

# Imports the given images into every node that lacks one of them.
import_missing() {
    local image node missing=()
    k3d cluster list "${CLUSTER}" >/dev/null 2>&1 || return 0
    for image in "$@"; do
        docker image inspect "${image}" >/dev/null 2>&1 || continue
        for node in $(docker ps --filter "label=k3d.cluster=${CLUSTER}" \
            --format '{{.Names}} {{.Label "k3d.role"}}' | awk '$2 == "server" || $2 == "agent" {print $1}'); do
            if ! docker exec "${node}" crictl inspecti "${image}" >/dev/null 2>&1; then
                missing+=("${image}")
                break
            fi
        done
    done
    if [ "${#missing[@]}" -eq 0 ]; then
        echo "📦 every image is already on the nodes of ${CLUSTER}"
        return 0
    fi
    echo "📦 import into k3d cluster ${CLUSTER}: ${missing[*]}"
    k3d image import --cluster "${CLUSTER}" --mode direct "${missing[@]}"
}

if [ "${1:-}" = --import-only ]; then
    # shellcheck disable=SC2046
    import_missing $(own_images) "${THIRD_PARTY[@]}"
    exit 0
fi

mkdir -p "${LOG_DIR}"

build() {
    local target="$1" image="$2" log="${LOG_DIR}/$1.log" output
    if [ -n "${image}" ]; then output=(-t "${image}"); else output=(--output type=cacheonly); fi
    if docker build --target "${target}" "${output[@]}" "${REPO_ROOT}" >"${log}" 2>&1; then
        echo "   ✓ ${image:-${target}}"
    else
        echo "   ✗ ${image:-${target}} (see ${log})" >&2
        return 1
    fi
}

echo "🦀 cargo-chef cook (shared by the Rust targets)"
build cook ""

echo "🏗  images (logs in ${LOG_DIR})"
pids=()
for target in "${RUST_TARGETS[@]}" "${OTHER_TARGETS[@]}"; do
    build "${target}" "${PREFIX}-${target}:${TAG}" &
    pids+=("$!")
done
if docker build --target executor -t "${EXECUTOR_IMAGE}" "${REPO_ROOT}/deploy/executor" >"${LOG_DIR}/executor.log" 2>&1 \
    && docker build --target codex -t "${CODEX_IMAGE}" "${REPO_ROOT}/deploy/executor" >"${LOG_DIR}/codex.log" 2>&1; then
    echo "   ✓ ${EXECUTOR_IMAGE} ${CODEX_IMAGE}"
else
    echo "   ✗ executor images (see ${LOG_DIR}/executor.log, codex.log)" >&2
    failed=1
fi
for pid in "${pids[@]}"; do
    wait "${pid}" || failed=1
done
[ -z "${failed:-}" ] || exit 1

if k3d cluster list "${CLUSTER}" >/dev/null 2>&1; then
    echo "📦 import into k3d cluster ${CLUSTER}"
    # shellcheck disable=SC2046
    k3d image import --cluster "${CLUSTER}" --mode direct $(own_images)
    import_missing "${THIRD_PARTY[@]}"
fi
