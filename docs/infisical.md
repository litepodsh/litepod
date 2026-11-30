# Infisical runtime secrets

Use an Infisical Machine Identity with Universal Auth and read access to the
project, environment, and folder holding the application's secrets.

The organization API exposes the following operations under
`/api/v1/organizations/{organization_id}/secret-providers`.

| Method | Path | Operation |
| --- | --- | --- |
| POST | `/test` | Test Universal Auth and read the specified test secret |
| POST | Base path | Test and create a provider with deployment grants |
| GET | Base path | List provider IDs, aliases, and kinds |
| DELETE | `/{provider_id}` | Remove a provider and its grants |

Use an organization management credential to test, create, or delete a provider.
Send the connection fields shown below to the test endpoint. Include the
`alias` and `grants` fields for creation. A grant with an omitted or null
`environment_id` covers every environment in that Litepod project.

```json
{
  "alias": "infisical-prod",
  "base_url": "https://app.infisical.com",
  "client_id": "<machine-identity-client-id>",
  "client_secret": "<machine-identity-client-secret>",
  "project_id": "<infisical-project-id>",
  "environment_slug": "prod",
  "base_path": "/backend",
  "test_selector": "DB_PASSWORD",
  "grants": [
    {
      "project_id": "<litepod-project-id>",
      "environment_id": "<litepod-environment-id>"
    }
  ]
}
```

For a self-hosted instance, add its HTTPS origin to the comma-separated
`LITEPOD_INFISICAL_ALLOWED_ORIGINS` setting on the Litepod API process.

Set a runtime environment variable to a reference:

```dotenv
DB_PASSWORD=${{vault.infisical-prod.DB_PASSWORD}}
PAYMENTS_TOKEN=${{vault.infisical-prod.payments/API_TOKEN}}
```

Litepod resolves these references for local image deployments, including Git
builds that deploy through the local image rollout. Paths are relative to the
provider's base folder. Redeploy to pick up a rotated value. Resolved values
are passed to Podman as container environment variables and are visible to
users with permission to inspect the container.
