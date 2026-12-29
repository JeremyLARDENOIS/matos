output "issuer" {
  value = "${var.ferriskey_url}/realms/${ferriskey_realm.organization.name}"
}

output "realm" {
  value = ferriskey_realm.organization.name
}

output "console_client_id" {
  value = ferriskey_client.console.client_id
}

output "cli_client_id" {
  value = ferriskey_client.cli.client_id
}

output "console_client_uuid" {
  value = ferriskey_client.console.client_uuid
}

# The console signs out to its origin followed by "/" (apps/console/src/lib/oidc.ts).
output "console_post_logout_uris" {
  value = [for origin in var.console_origins : "${origin}/"]
}

output "api_client_uuid" {
  value = ferriskey_client.api.client_uuid
}

output "mcp_client_id" {
  value = ferriskey_client.mcp.client_id
}

output "agent_clients" {
  description = "client_id -> client_uuid of each agent."
  value       = { for name, client in ferriskey_client.agent : client.client_id => client.client_uuid }
}

output "api_resource" {
  value = var.api_resource
}

output "admin_role_uuid" {
  description = "matos-admin; the bootstrap script grants it to ADMIN_USERNAME."
  value       = ferriskey_role.admin.role_uuid
}

output "provisioner_client_id" {
  value = ferriskey_client.provisioner.client_id
}

output "provisioner_client_uuid" {
  value = ferriskey_client.provisioner.client_uuid
}

output "provisioner_role_uuid" {
  description = "matos-provisioner; the bootstrap script grants it to the provisioner's service account."
  value       = ferriskey_role.provisioner.role_uuid
}

output "pdp_role_uuid" {
  description = "matos-pdp; the bootstrap script grants it to the API's service account."
  value       = ferriskey_role.pdp.role_uuid
}
