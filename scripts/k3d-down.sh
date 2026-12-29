#!/usr/bin/env bash
# Deletes the local k3d cluster `matos` (and its volumes), nothing else. The
# terraform state and the FerrisKey credentials in .tmp/k3d/ described that
# cluster's FerrisKey and go with it; the generated secrets (secrets.env) stay
# and are reused by the next ./scripts/k3d-up.sh.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
STATE_DIR="${REPO_ROOT}/.tmp/k3d"
CLUSTER="matos"

command -v k3d >/dev/null 2>&1 || { echo "❌ k3d is required" >&2; exit 1; }

if k3d cluster list "${CLUSTER}" >/dev/null 2>&1; then
    k3d cluster delete "${CLUSTER}"
else
    echo "no k3d cluster ${CLUSTER}"
fi
rm -f "${STATE_DIR}/ferriskey.env" "${STATE_DIR}"/terraform/terraform.tfstate*
