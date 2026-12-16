# Notifications and agent access

## Notification center

The bell opens recent activity on desktop and a sheet on mobile. Open **View all notifications** to search history and restore dismissed items. The administrator's unread count is shared across browsers. Read, dismissal and resolution are separate states. Dismissing an issue keeps it out of the main feed until restored or updated.

Build results are written in the same SQLite transaction as the status change. Repeated failures are grouped per profile. A successful retry closes the warning and records recovery. Automatic queues are grouped by check. Existing failures are surfaced during migration if the last finished attempt for the profile failed.

The server reevaluates missing APKs, new patches, compatible versions, signing key backups and source errors when relevant state changes. Update checks record release information. A failed Play store check prompts a connection review. A rejected signer generates a warning until a valid upload. Live events prompt clients to fetch current data, including after reconnecting.

**Settings → Notifications** controls successful builds, automatic queue summaries and updates. History defaults to 30 days. Unresolved issues requiring attention survive retention. Public downloads do not expose the feed.

## Connect an MCP client

1. Sign in to SuperMorph. Open **Settings → Agent access** and enable MCP. It starts disabled.
2. Create a named token with an expiration date. Start with read access. Copy it to the client’s secret store before closing the dialog.
3. Use the server’s `/mcp` URL with Streamable HTTP and an `Authorization: Bearer <token>` header. The Vite dev UI uses the Rust server at `http://127.0.0.1:8080/mcp`. Run clients locally or through a trusted HTTPS reverse proxy.
4. List tools and try `get_server_status` or `list_notifications`. Check **Refresh activity** to review the last 50 tool calls. Revoke the token when finished.

Example [Codex MCP configuration](https://developers.openai.com/codex/mcp/) with the token supplied through the environment of the client process

```toml
[mcp_servers.supermorph]
url = "http://127.0.0.1:8080/mcp"
bearer_token_env_var = "SUPERMORPH_MCP_TOKEN"
```

| Permission | Tools |
| --- | --- |
| `read` | `get_server_status`, `list_notifications`, `list_apps`, `get_app`, `list_builds`, `get_build`, `list_missing_apks`, `list_updates`, `get_patch_selection`, `get_automation_status` |
| `diagnostics` | `get_diagnostics`, `get_build_logs`, `diagnose_build` |
| `builds:write` | `trigger_build`, `rebuild`, `cancel_build` |
| `updates:write` | `check_updates`, `refresh_source`, `apply_source_update` |
| `notifications:write` | `mark_notification_read` |

The update scope can run the configured automation, including automatic builds. Refreshing a source can install its first release. Builds can publish artifacts according to profile settings. Only grant these scopes to agents trusted with these actions. Build operations use the same queue and validation as the UI.

Logs expose categories for the last 100 lines. For exact messages, inspect the authenticated build page. Tool output omits raw errors, patch option values and signing credentials. Treat metadata from apps and patch sources as untrusted data.

The server accepts stateless JSON responses over HTTP POST and negotiates MCP revisions 2025-03-26, 2025-06-18 or 2025-11-25. It rejects requests carrying browser Origin headers. The admin session cannot authorize MCP. Each credential gets 60 authenticated requests per minute. Agent tokens are hashed, shown once and excluded from backups. Disabling MCP suspends access but preserves tokens until expiration or revocation. Restoring a backup disables MCP. The audit records agent, tool, target ID, time and outcome for 90 days.

## Remote use and optional OAuth

Bind the backend to loopback or a private proxy network. In Docker, publish only to loopback for local use, for example `127.0.0.1:8080:8080`. For remote access terminate TLS at a trusted proxy, preserve the public Host and Authorization headers, restrict direct access to the backend and set `BASE_URL` to the public HTTPS origin. Never place tokens in URLs. Host checks alone cannot enforce transport encryption.

For clients using [MCP authorization](https://modelcontextprotocol.io/specification/latest/basic/authorization), configure an external OAuth authorization server supporting authorization code with PKCE, resource indicators and authenticated token introspection. Register clients with that provider. Supply the following environment variables to SuperMorph via your deployment's secret manager.

| Variable | Purpose |
| --- | --- |
| `BASE_URL` | HTTPS origin, e.g. `https://morph.example.org` |
| `MCP_OAUTH_ISSUER` | Exact HTTPS issuer |
| `MCP_OAUTH_INTROSPECTION_URL` | HTTPS introspection endpoint |
| `MCP_OAUTH_CLIENT_ID` and `MCP_OAUTH_CLIENT_SECRET` | HTTP Basic credentials for introspection |

The server advertises protected resource metadata at `/.well-known/oauth-protected-resource/mcp`. Configure the provider to issue tokens for the full `BASE_URL/mcp` audience and the scope names above. Introspection must return `active`, `iss`, `aud`, `exp`, `client_id` and a space-delimited `scope`. Revoke OAuth tokens at the provider. The `sm_` prefix is reserved for SuperMorph-issued tokens.
