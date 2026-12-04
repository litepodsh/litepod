# Cloudflare DNS zones

Create a Cloudflare API token with **Zone → Zone → Read**, scoped to the zone
you want to register. Copy the Zone ID from the zone's dashboard. Litepod uses
this permission to verify that the token can read the specified zone.

Use an organization management credential for the following requests under
`/api/v1/organizations/{organization_id}/dns-providers/cloudflare`.

| Method | Path | Operation |
| --- | --- | --- |
| POST | `/test` | Check access and return the zone ID and name |
| POST | Base path | Verify the zone and save its token encrypted |
| GET | Base path | List the organization's registered zones |
| DELETE | `/{zone_id}` | Remove the local registration |

Send the same JSON to test or register a zone:

```json
{
  "zone_id": "0123456789abcdef0123456789abcdef",
  "api_token": "<cloudflare-api-token>"
}
```

Responses include the zone ID and name. This API currently manages Litepod's
zone registrations. DNS record provisioning and DNS-01 certificates are pending.
