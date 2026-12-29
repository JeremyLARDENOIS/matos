#!/usr/bin/env bash
# Declares the demo organization's realm and clients in FerrisKey, then
# registers the organization in Matos so the API trusts its issuer.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TF_SOURCE="${REPO_ROOT}/deploy/ferriskey/terraform"
TF_DIR="${TF_DIR:-${TF_SOURCE}}"
if [ "${TF_DIR}" != "${TF_SOURCE}" ]; then
    mkdir -p "${TF_DIR}"
    cp "${TF_SOURCE}"/*.tf "${TF_DIR}/"
fi
FERRISKEY_URL="${FERRISKEY_URL:-http://localhost:4110}"
ORGANIZATION_NAME="${ORGANIZATION_NAME:-Matos Demo}"

for tool in terraform docker curl jq; do
    command -v "${tool}" >/dev/null 2>&1 || { echo "❌ ${tool} is required" >&2; exit 1; }
done

echo "🏛  realm and clients (${TF_DIR})"
terraform -chdir="${TF_DIR}" init -input=false -no-color >/dev/null
TF_VAR_ferriskey_url="${FERRISKEY_URL}" \
    terraform -chdir="${TF_DIR}" apply -auto-approve -input=false -no-color | tail -1

ISSUER="$(terraform -chdir="${TF_DIR}" output -raw issuer)"
REALM="$(terraform -chdir="${TF_DIR}" output -raw realm)"
CONSOLE_CLIENT_ID="$(terraform -chdir="${TF_DIR}" output -raw console_client_id)"
CLI_CLIENT_ID="$(terraform -chdir="${TF_DIR}" output -raw cli_client_id)"
CONSOLE_CLIENT_UUID="$(terraform -chdir="${TF_DIR}" output -raw console_client_uuid)"
CONSOLE_POST_LOGOUT_URIS="$(terraform -chdir="${TF_DIR}" output -json console_post_logout_uris)"
API_CLIENT_UUID="$(terraform -chdir="${TF_DIR}" output -raw api_client_uuid)"
API_RESOURCE="$(terraform -chdir="${TF_DIR}" output -raw api_resource)"
MCP_CLIENT_ID="$(terraform -chdir="${TF_DIR}" output -raw mcp_client_id)"
AGENT_CLIENTS="$(terraform -chdir="${TF_DIR}" output -json agent_clients)"
ADMIN_ROLE_UUID="$(terraform -chdir="${TF_DIR}" output -raw admin_role_uuid)"
PROVISIONER_CLIENT_ID="$(terraform -chdir="${TF_DIR}" output -raw provisioner_client_id)"
PROVISIONER_CLIENT_UUID="$(terraform -chdir="${TF_DIR}" output -raw provisioner_client_uuid)"
PROVISIONER_ROLE_UUID="$(terraform -chdir="${TF_DIR}" output -raw provisioner_role_uuid)"
PDP_ROLE_UUID="$(terraform -chdir="${TF_DIR}" output -raw pdp_role_uuid)"
ADMIN_USERNAME="${ADMIN_USERNAME:-demo}"

# What provider 0.1.0 cannot declare: token exchange, resource ownership and
# exchange policies, through the admin API. Every call below converges.
ADMIN_TOKEN="$(curl -fsS -X POST "${FERRISKEY_URL}/realms/master/protocol/openid-connect/token" \
    -d grant_type=password -d client_id=admin-cli \
    -d "username=${FERRISKEY_ADMIN_USER:-admin}" -d "password=${FERRISKEY_ADMIN_PASSWORD:-admin}" \
    | jq -r .access_token)"
admin() {
    local method="$1" path="$2" body="${3:-}"
    curl -fsS -X "${method}" "${FERRISKEY_URL}/realms/${REALM}${path}" \
        -H "Authorization: Bearer ${ADMIN_TOKEN}" -H 'content-type: application/json' \
        ${body:+-d "${body}"}
}
ensure_policy() {
    local client_uuid="$1" target="$2" impersonation="$3" delegation="$4"
    if admin GET "/clients/${client_uuid}/token-exchange-policies" \
        | jq -e --arg t "${target}" '(if type == "array" then . else .data end)[] | select(.target_audience == $t)' >/dev/null; then
        return
    fi
    admin POST "/clients/${client_uuid}/token-exchange-policies" \
        "{\"target_audience\":\"${target}\",\"allow_impersonation\":${impersonation},\"allow_delegation\":${delegation}}" >/dev/null
}

# FerrisKey keeps the post-logout redirect URIs apart from the redirect URIs
# and rejects a sign-out to any URI missing from that list.
echo "🚪 post-logout redirects of ${CONSOLE_CLIENT_ID}"
registered_logout_uris="$(admin GET "/clients/${CONSOLE_CLIENT_UUID}/post-logout-redirects" \
    | jq -c '[(if type == "array" then . else .data end)[]?.value]')"
for uri in $(jq -r '.[]' <<<"${CONSOLE_POST_LOGOUT_URIS}"); do
    jq -e --arg u "${uri}" 'index($u)' <<<"${registered_logout_uris}" >/dev/null && continue
    admin POST "/clients/${CONSOLE_CLIENT_UUID}/post-logout-redirects" \
        "$(jq -cn --arg u "${uri}" '{value: $u, enabled: true}')" >/dev/null
done

echo "🔁 token exchange: ${API_RESOURCE} owned by matos-api, api -> agents -> ${MCP_CLIENT_ID}"
admin PUT /settings "{\"allowed_resources\":[\"${API_RESOURCE}\"]}" >/dev/null
admin PUT /resource-owners "{\"owners\":[{\"uri\":\"${API_RESOURCE}\",\"client_id\":\"${API_CLIENT_UUID}\"}]}" >/dev/null
admin PATCH "/clients/${API_CLIENT_UUID}" '{"token_exchange_enabled":true}' >/dev/null
for agent in $(jq -r 'keys[]' <<<"${AGENT_CLIENTS}"); do
    agent_uuid="$(jq -r --arg a "${agent}" '.[$a]' <<<"${AGENT_CLIENTS}")"
    admin PATCH "/clients/${agent_uuid}" '{"token_exchange_enabled":true}' >/dev/null
    # The API turns the user's token into one addressed to the agent...
    ensure_policy "${API_CLIENT_UUID}" "${agent}" true false
    # ...which the agent exchanges, as itself, for a delegated MCP token.
    ensure_policy "${agent_uuid}" "${MCP_CLIENT_ID}" false true
done

# The role is declared above but granted here: the provider has no resource
# for the grant that converges with a user created by self-registration.
# Assigning a role the user already holds answers 500, hence the check first.
admin_user_id="$(admin GET "/users" \
    | jq -r --arg u "${ADMIN_USERNAME}" '(if type == "array" then . else .data end)[]? | select(.username == $u) | .id' \
    | head -1)"
if [ -n "${admin_user_id}" ]; then
    echo "👑 ${ADMIN_USERNAME} -> matos-admin"
    if ! admin GET "/users/${admin_user_id}/roles" \
        | jq -e '(if type == "array" then . else .data end)[]? | select(.name == "matos-admin")' >/dev/null; then
        admin POST "/users/${admin_user_id}/roles/${ADMIN_ROLE_UUID}" >/dev/null
    fi
else
    echo "ℹ️  no user ${ADMIN_USERNAME} yet: register it, then run this script again to grant matos-admin"
fi

# The provisioner's service account manages the agents' clients, and only
# that. Same check-first as above: granting a held role answers 500.
provisioner_account="service-account-${PROVISIONER_CLIENT_ID}"
provisioner_user_id="$(admin GET "/users" \
    | jq -r --arg u "${provisioner_account}" '(if type == "array" then . else .data end)[]? | select(.username == $u) | .id' \
    | head -1)"
[ -n "${provisioner_user_id}" ] || { echo "❌ no user ${provisioner_account}" >&2; exit 1; }
echo "🛠  ${provisioner_account} -> matos-provisioner"
if ! admin GET "/users/${provisioner_user_id}/roles" \
    | jq -e '(if type == "array" then . else .data end)[]? | select(.name == "matos-provisioner")' >/dev/null; then
    admin POST "/users/${provisioner_user_id}/roles/${PROVISIONER_ROLE_UUID}" >/dev/null
fi

# The API asks the realm's AuthZEN decision point as its own service account,
# which holds the evaluate permission and nothing else.
api_account="service-account-matos-api"
api_user_id="$(admin GET "/users" \
    | jq -r --arg u "${api_account}" '(if type == "array" then . else .data end)[]? | select(.username == $u) | .id' \
    | head -1)"
[ -n "${api_user_id}" ] || { echo "❌ no user ${api_account}" >&2; exit 1; }
echo "⚖️  ${api_account} -> matos-pdp"
if ! admin GET "/users/${api_user_id}/roles" \
    | jq -e '(if type == "array" then . else .data end)[]? | select(.name == "matos-pdp")' >/dev/null; then
    admin POST "/users/${api_user_id}/roles/${PDP_ROLE_UUID}" >/dev/null
fi

echo "📜 Cedar schema and policies -> ${REALM} (deploy/ferriskey/authz)"
FERRISKEY_URL="${FERRISKEY_URL}" REALM="${REALM}" ADMIN_TOKEN="${ADMIN_TOKEN}" \
    "${REPO_ROOT}/deploy/ferriskey/authz/push.sh"

client_secret() {
    admin GET "/clients/$1/client-secret" | jq -r '.data.client_secret // .client_secret'
}
API_SECRET="$(client_secret "${API_CLIENT_UUID}")"
PROVISIONER_SECRET="$(client_secret "${PROVISIONER_CLIENT_UUID}")"
AGENT_CREDENTIALS=""
for agent in $(jq -r 'keys[]' <<<"${AGENT_CLIENTS}"); do
    secret="$(client_secret "$(jq -r --arg a "${agent}" '.[$a]' <<<"${AGENT_CLIENTS}")")"
    AGENT_CREDENTIALS="${AGENT_CREDENTIALS}${AGENT_CREDENTIALS:+,}${agent}=${secret}"
done

if [ -n "${CREDENTIALS_FILE:-}" ]; then
    (
        umask 077
        printf 'EXCHANGE_CLIENT_ID=matos-api\nEXCHANGE_CLIENT_SECRET=%s\nAGENT_CREDENTIALS=%s\nPROVISIONER_CLIENT_ID=%s\nPROVISIONER_CLIENT_SECRET=%s\n' \
            "${API_SECRET}" "${AGENT_CREDENTIALS}" "${PROVISIONER_CLIENT_ID}" "${PROVISIONER_SECRET}" >"${CREDENTIALS_FILE}"
    )
fi

echo "🏢 organization ${REALM} -> ${ISSUER}"
if [ -n "${MATOS_PSQL:-}" ]; then
    # shellcheck disable=SC2206
    psql_cmd=(${MATOS_PSQL})
else
    psql_cmd=(docker compose -f "${REPO_ROOT}/docker-compose.yml" exec -T postgres psql -U matos -d matos)
fi
"${psql_cmd[@]}" -v ON_ERROR_STOP=1 \
    -v slug="${REALM}" -v name="${ORGANIZATION_NAME}" -v issuer="${ISSUER}" >/dev/null <<'SQL'
INSERT INTO organizations (id, slug, name, issuer_url)
VALUES (gen_random_uuid(), :'slug', :'name', :'issuer')
ON CONFLICT (slug) DO UPDATE SET name = EXCLUDED.name, issuer_url = EXCLUDED.issuer_url;
SQL

if [ -n "${CREDENTIALS_FILE:-}" ]; then
    echo "✅ ready, credentials in ${CREDENTIALS_FILE}"
    exit 0
fi

cat <<SUMMARY

✅ ready

   Console (apps/console/.env):
     VITE_OIDC_ISSUER_URL=${ISSUER}
     VITE_OIDC_CLIENT_ID=${CONSOLE_CLIENT_ID}
     VITE_OIDC_RESOURCE=${API_RESOURCE}

   CLI (device authorization grant, public client):
     client_id=${CLI_CLIENT_ID}  resource=${API_RESOURCE}

   API and worker (.env) — secrets are printed, not written: they belong in
   whatever holds your secrets, not in the working tree:
     EXCHANGE_CLIENT_ID=matos-api
     EXCHANGE_CLIENT_SECRET=${API_SECRET}
     AGENT_CREDENTIALS=${AGENT_CREDENTIALS}
     PROVISIONER_CLIENT_ID=${PROVISIONER_CLIENT_ID}
     PROVISIONER_CLIENT_SECRET=${PROVISIONER_SECRET}
     DELEGATION_KEY=<openssl rand -base64 32, the same for the API and the worker>
     SECRETS_KEY=<openssl rand -base64 32, distinct from DELEGATION_KEY, the same for the API and the worker>

   Create your account from the console's login page ("Register"): FerrisKey
   has no admin API to set a password, so self-registration is the way in.
SUMMARY
