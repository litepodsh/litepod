# Azure Key Vault runtime secrets

Use an Azure App Registration (service principal) with read-only access to the
vault: the `Key Vault Secrets User` RBAC role, or an access policy with `Get`
and `List` on secrets.

Azure Key Vault providers use the same organization API as
[Infisical](infisical.md), under
`/api/v1/organizations/{organization_id}/secret-providers`. The test endpoint
gets a token and lists one secret name. A successful test confirms the
credentials and vault access without requiring a secret name.

```json
{
  "alias": "azure-prod",
  "vault_uri": "https://contoso-prod.vault.azure.net/",
  "tenant_id": "<directory-tenant-id>",
  "client_id": "<application-client-id>",
  "client_secret": "<client-secret-value>",
  "grants": [
    {
      "project_id": "<litepod-project-id>",
      "environment_id": "<litepod-environment-id>"
    }
  ]
}
```

Send everything except `alias` and `grants` to `POST /test`. A grant with an
omitted or null `environment_id` covers every environment in that Litepod
project. The client secret is stored encrypted with `ENCRYPTION_KEY`.

Only the Azure public cloud (`*.vault.azure.net`) is supported.

Reference a secret by its Key Vault name. Names allow only letters, digits, and
dashes:

```dotenv
DB_PASSWORD=${{vault.azure-prod.db-password}}
```

Litepod reads the current version at deploy time and keeps it in memory. It
passes the value to the container and never writes it to the database. Resolved
values are redacted from deployment logs. A deployment fails if a referenced
provider is not granted to the application's project or environment, or if a
secret is missing. Redeploy to pick up a rotated value. Other details follow
the Infisical provider: references are allowed only in runtime variables, and
only for local image deployments.
