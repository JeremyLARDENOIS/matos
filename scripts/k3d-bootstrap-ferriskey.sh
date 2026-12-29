#!/usr/bin/env bash
# scripts/bootstrap-ferriskey.sh against the FerrisKey of the k3d cluster: realm,
# clients, exchange policies, Cedar policies, organization row in the cluster's
# Postgres. Idempotent: run it again once `demo` registered to grant matos-admin.
# State and credentials stay under .tmp/k3d/ (git-ignored); nothing is printed.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
STATE_DIR="${REPO_ROOT}/.tmp/k3d"
CONTEXT="${KUBE_CONTEXT:-k3d-matos}"
SECRETS_FILE="${STATE_DIR}/secrets.env"

[ -f "${SECRETS_FILE}" ] || { echo "❌ ${SECRETS_FILE} is missing: run ./scripts/k3d-up.sh first" >&2; exit 1; }
# shellcheck disable=SC1090
source "${SECRETS_FILE}"

export FERRISKEY_URL="${FERRISKEY_URL:-http://auth.localhost}"
export FERRISKEY_ADMIN_USER=admin
export FERRISKEY_ADMIN_PASSWORD
export TF_DIR="${STATE_DIR}/terraform"
export TF_VAR_admin_password="${FERRISKEY_ADMIN_PASSWORD}"
export TF_VAR_console_origins='["http://matos.localhost"]'
# The API resource indicator, an identifier only: FerrisKey refuses http outside loopback hosts.
export TF_VAR_api_resource="https://matos.localhost"
export MATOS_PSQL="kubectl --context ${CONTEXT} -n matos-data exec -i postgres-0 -- psql -U matos -d matos"
export CREDENTIALS_FILE="${STATE_DIR}/ferriskey.env"

exec "${REPO_ROOT}/scripts/bootstrap-ferriskey.sh"
