#!/usr/bin/env bash
# Runs the whole Matos platform in the local k3d cluster `matos`: Postgres and
# Iggy (matos-data), FerrisKey (ferriskey), the chart (matos) and the executor
# Jobs (matos-tasks). Idempotent: every step converges, run it again at will.
#
#   SKIP_BUILD=1   reuse the :k3d images already built (imports the missing ones)
#
# Generated secrets live in .tmp/k3d/ (git-ignored) and are never printed.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CLUSTER="matos"
CONTEXT="k3d-${CLUSTER}"
K3D_DIR="${REPO_ROOT}/deploy/k3d"
MANIFESTS="${K3D_DIR}/manifests"
STATE_DIR="${REPO_ROOT}/.tmp/k3d"
SECRETS_FILE="${STATE_DIR}/secrets.env"
CREDENTIALS_FILE="${STATE_DIR}/ferriskey.env"
RELEASE="matos"
CHART="${REPO_ROOT}/deploy/helm/matos"
VALUES="${K3D_DIR}/values-k3d.yaml"
PG_HOST="postgres.matos-data.svc.cluster.local"

for tool in k3d kubectl helm docker terraform curl jq openssl; do
    command -v "${tool}" >/dev/null 2>&1 || { echo "❌ ${tool} is required" >&2; exit 1; }
done

kc() { kubectl --context "${CONTEXT}" "$@"; }
hc() { helm --kube-context "${CONTEXT}" "$@"; }
step() { echo; echo "▶ $*"; }

wait_http() {
    local url="$1" deadline=$((SECONDS + ${2:-180}))
    until [ "$(curl -s -o /dev/null -w '%{http_code}' "${url}")" = 200 ]; do
        [ "${SECONDS}" -lt "${deadline}" ] || { echo "❌ ${url} did not answer 200" >&2; exit 1; }
        sleep 2
    done
}

# Applies a generic Secret from KEY=VALUE lines on stdin; prints created/configured/unchanged.
apply_secret() {
    local namespace="$1" name="$2" env_file
    env_file="$(mktemp "${STATE_DIR}/secret.XXXXXX")"
    chmod 600 "${env_file}"
    cat >"${env_file}"
    kc -n "${namespace}" create secret generic "${name}" --from-env-file="${env_file}" \
        --dry-run=client -o yaml | kc apply -f - | awk '{print $NF}'
    rm -f "${env_file}"
}

ensure_namespace() {
    kc create namespace "$1" --dry-run=client -o yaml | kc apply -f - >/dev/null
}

step "cluster ${CLUSTER}"
if ! k3d cluster list "${CLUSTER}" >/dev/null 2>&1; then
    k3d cluster create --config "${K3D_DIR}/cluster.yaml"
fi
kc wait --for=condition=Ready nodes --all --timeout=180s >/dev/null
until kc -n kube-system get deployment traefik >/dev/null 2>&1; do sleep 2; done
kc -n kube-system rollout status deployment/traefik --timeout=300s

step "images"
if [ "${SKIP_BUILD:-0}" = 1 ]; then
    "${REPO_ROOT}/scripts/k3d-build-images.sh" --import-only
else
    "${REPO_ROOT}/scripts/k3d-build-images.sh"
fi

step "CoreDNS: *.localhost -> Traefik inside the cluster"
if [ "$(kc apply -f "${MANIFESTS}/coredns-custom.yaml" | awk '{print $NF}')" != unchanged ]; then
    kc -n kube-system rollout restart deployment/coredns
fi
kc -n kube-system rollout status deployment/coredns --timeout=120s

step "generated secrets (${SECRETS_FILE})"
mkdir -p "${STATE_DIR}"
if [ ! -f "${SECRETS_FILE}" ]; then
    if kc -n matos-data get secret postgres >/dev/null 2>&1; then
        echo "❌ ${SECRETS_FILE} is gone but the cluster was initialised with it: ./scripts/k3d-down.sh, then run this again" >&2
        exit 1
    fi
    (
        umask 077
        cat >"${SECRETS_FILE}" <<SECRETS
POSTGRES_PASSWORD=$(openssl rand -hex 24)
IGGY_PASSWORD=$(openssl rand -hex 24)
FERRISKEY_ADMIN_PASSWORD=$(openssl rand -hex 16)
EGRESS_PROXY_DB_PASSWORD=$(openssl rand -hex 24)
DELEGATION_KEY=$(openssl rand -base64 32)
SECRETS_KEY=$(openssl rand -base64 32)
S3_ACCESS_KEY=matos-$(openssl rand -hex 4)
S3_SECRET_KEY=$(openssl rand -hex 24)
SECRETS
    )
    echo "generated"
else
    echo "reused"
fi
# shellcheck disable=SC1090
source "${SECRETS_FILE}"

step "matos-data: Postgres 17, Iggy 0.9.0"
ensure_namespace matos-data
printf 'password=%s\n' "${POSTGRES_PASSWORD}" | apply_secret matos-data postgres >/dev/null
printf 'username=iggy\npassword=%s\n' "${IGGY_PASSWORD}" | apply_secret matos-data iggy >/dev/null
kc -n matos-data create configmap postgres-init \
    --from-file=init-databases.sh="${REPO_ROOT}/deploy/postgres/init-databases.sh" \
    --dry-run=client -o yaml | kc apply -f - >/dev/null
kc apply -f "${MANIFESTS}/data.yaml"
kc -n matos-data rollout status statefulset/postgres --timeout=300s
kc -n matos-data rollout status statefulset/iggy --timeout=300s

step "ferriskey: FerrisKey 0.10.2"
ensure_namespace ferriskey
printf 'password=%s\nurl=postgresql://matos:%s@%s:5432/ferriskey\n' "${POSTGRES_PASSWORD}" "${POSTGRES_PASSWORD}" "${PG_HOST}" \
    | apply_secret ferriskey ferriskey-db >/dev/null
printf 'password=%s\n' "${FERRISKEY_ADMIN_PASSWORD}" | apply_secret ferriskey ferriskey-admin >/dev/null
kc apply -f "${MANIFESTS}/ferriskey-migrations.yaml"
kc -n ferriskey wait --for=condition=complete job/ferriskey-migrations --timeout=600s
kc apply -f "${MANIFESTS}/ferriskey.yaml"
kc -n ferriskey rollout status deployment/ferriskey-api --timeout=300s
kc -n ferriskey rollout status deployment/ferriskey-webapp --timeout=300s
wait_http "http://auth.localhost/realms/master/.well-known/openid-configuration"

apply_matos_secrets() {
    local credentials=""
    [ -f "${CREDENTIALS_FILE}" ] && credentials="$(cat "${CREDENTIALS_FILE}")"
    {
        echo "DATABASE_URL=postgres://matos:${POSTGRES_PASSWORD}@${PG_HOST}:5432/matos"
        echo "EGRESS_PROXY_DATABASE_URL=postgres://matos_egress_proxy:${EGRESS_PROXY_DB_PASSWORD}@${PG_HOST}:5432/matos"
        echo "DELEGATION_KEY=${DELEGATION_KEY}"
        echo "SECRETS_KEY=${SECRETS_KEY}"
        echo "IGGY_USERNAME=iggy"
        echo "IGGY_PASSWORD=${IGGY_PASSWORD}"
        [ -z "${credentials}" ] || echo "${credentials}"
    } | apply_secret matos matos
    printf 'access-key=%s\nsecret-key=%s\n' "${S3_ACCESS_KEY}" "${S3_SECRET_KEY}" | apply_secret matos matos-s3
}

step "matos: secrets and migrations"
ensure_namespace matos
SECRET_CHANGES="$(apply_matos_secrets | sort -u | tr '\n' ' ')"
kc -n matos delete job matos-migrations --ignore-not-found --wait >/dev/null
if kc -n matos get deployment matos-api >/dev/null 2>&1; then
    FRESH_INSTALL=0
    # The Job deleted above comes back with the current image; running pods are untouched.
    hc upgrade --install "${RELEASE}" "${CHART}" -n matos -f "${VALUES}" >/dev/null
else
    FRESH_INSTALL=1
    # Migrations first: only the Job (and the bundled RustFS) before any app pod.
    hc upgrade --install "${RELEASE}" "${CHART}" -n matos -f "${VALUES}" \
        --set api.enabled=false,mcpKanban.enabled=false,worker.enabled=false \
        --set exporter.enabled=false,console.enabled=false,executor.enabled=false >/dev/null
fi
kc -n matos wait --for=condition=complete job/matos-migrations --timeout=600s

step "egress proxy role (deploy/postgres/egress-proxy-role.sql)"
kc -n matos-data exec -i postgres-0 -- psql -q -v ON_ERROR_STOP=1 -U matos -d matos \
    <"${REPO_ROOT}/deploy/postgres/egress-proxy-role.sql"
printf "ALTER ROLE matos_egress_proxy PASSWORD '%s';\n" "${EGRESS_PROXY_DB_PASSWORD}" \
    | kc -n matos-data exec -i postgres-0 -- psql -q -v ON_ERROR_STOP=1 -U matos -d matos
echo "matos_egress_proxy ready"

step "FerrisKey bootstrap (realm, clients, policies, organization)"
"${REPO_ROOT}/scripts/k3d-bootstrap-ferriskey.sh"
SECRET_CHANGES="${SECRET_CHANGES} $(apply_matos_secrets | sort -u | tr '\n' ' ')"

step "helm ${RELEASE} (deploy/k3d/values-k3d.yaml)"
hc upgrade --install "${RELEASE}" "${CHART}" -n matos -f "${VALUES}" >/dev/null
kc apply -f "${MANIFESTS}/matos-ingress.yaml" -f "${MANIFESTS}/networkpolicy-captain.yaml"
if [ "${FRESH_INSTALL}" = 0 ] && { [ "${SKIP_BUILD:-0}" != 1 ] || [[ "${SECRET_CHANGES}" == *configured* ]]; }; then
    echo "new images or secrets: restarting the deployments"
    kc -n matos rollout restart deployment -l "app.kubernetes.io/instance=${RELEASE}"
fi
for deployment in $(kc -n matos get deployment -l "app.kubernetes.io/instance=${RELEASE}" -o name); do
    kc -n matos rollout status "${deployment}" --timeout=300s
done
kc -n matos rollout status statefulset/matos-rustfs --timeout=300s
kc -n matos wait --for=condition=complete job/matos-s3-bucket --timeout=600s
wait_http "http://matos.localhost/"

cat <<SUMMARY

✅ Matos runs in k3d (context ${CONTEXT})

   Console           http://matos.localhost
   API               http://matos.localhost/api
   MCP               http://matos.localhost/mcp
   FerrisKey         http://auth.localhost (issuer http://auth.localhost/realms/matos)
   FerrisKey admin   http://admin.auth.localhost (user admin, password FERRISKEY_ADMIN_PASSWORD in ${SECRETS_FILE})

   First user: register "demo" from the console's login page, then
   ./scripts/k3d-bootstrap-ferriskey.sh to grant it matos-admin.
SUMMARY
