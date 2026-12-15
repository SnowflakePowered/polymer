# Keyserver

A Cloudflare Worker that gives API secrets (such as ScreenScraper developer credentials) to plugins whose signature checks out against [polymer-index](https://github.com/SnowflakePowered/polymer-index). The official instance runs at `https://keyserver.polymer.gg`. Plugin authors may run their own instance and point their plugins at it.

## Plugin manifest

Plugins name the keyserver that holds each secret, the secret's fields, and the hosts the secret may be sent to. `hosts` must be in `allowed-hosts` and not in `insecure-hosts`. The keyserver must use https, except on loopback addresses.

```toml
[plugin.permissions.net]
allowed-hosts = ["api.screenscraper.fr"]

[plugin.secrets.screenscraper]
keyserver = "https://keyserver.polymer.gg"
fields = ["devid", "devpassword"]
hosts = ["api.screenscraper.fr"]
```

## Protocol

All responses are JSON with `Cache-Control: no-store`. Errors are `{ "error": "…" }`. Each IP gets 30 requests per minute.

### Packed plugins: `POST /v1/attest`

```json
{ "hash": "<base64 BLAKE2b-512 of the asar, without the signature trailer>", "signature": "<the minisign signature from the trailer>", "secrets": ["screenscraper"] }
```

The trusted comment (`id=… version=…`) names the plugin. The signature must come from a key that polymer-index registers for the plugin's scope, or from an official repository's key for unscoped ids.

### Unpacked plugins: `GET /v1/nonce`, then `POST /v1/attest/debug`

`GET /v1/nonce` returns `{ "nonce": "…", "expiresAt": <unix seconds> }`. The nonce is valid for five minutes. The host signs the nonce's UTF-8 bytes with the author's key, from `--debug-priv-key` or the `POLYMER_DEBUG_PRIV_KEY` environment variable (which may be set in a `.env` file in the working directory), as a prehashed minisign signature with trusted comment `id=<plugin id> keyserver=<keyserver origin>`. The keyserver checks the origin against its `ORIGIN` variable, so another keyserver cannot relay its nonce:

```json
{ "id": "screenscraper", "nonce": "…", "signature": "<minisign signature>", "secrets": ["screenscraper"] }
```

### Response

```json
{ "secrets": { "screenscraper": { "devid": "…", "devpassword": "…" } }, "expiresAt": <unix seconds> }
```

Secrets expire after 24 hours. The client attests again before then, and when the plugin calls `secrets.invalidate`.

## Storage

The `STORE` KV namespace holds:

| Key | Value |
| --- | --- |
| `index` | Mirrored polymer-index keys, `{ official: [...], scopes: { scope: [...] } }`. Written hourly by the cron trigger, and by the first request that finds it missing. |
| `secret:<name>` | The secret's fields, e.g. `{ "devid": "…", "devpassword": "…" }`. |
| `grant:<plugin id>` | Secret names the plugin may receive, e.g. `["screenscraper"]`. |
| `revoked:<plugin id>` | Any value; refuses every version of the plugin. |
| `revoked:<plugin id>@<version>` | Any value; refuses one release. |
| `revoked-key:<key id>` | Any value; refuses a signing key (16 hex digits). |

## Operations

```sh
npm install
npx wrangler secret put NONCE_KEY
npx wrangler deploy
npx wrangler kv key put --remote --binding STORE grant:screenscraper '["screenscraper"]'
npx wrangler kv key put --remote --binding STORE secret:screenscraper '{"devid":"…","devpassword":"…"}'
```

Rotating a secret is a new `secret:<name>` value. Clients pick it up on their next attestation.

For local development, put `NONCE_KEY=…` and `ORIGIN=http://127.0.0.1:8787` in `.dev.vars`, run `npm run dev`, and trigger the index sync with `curl "http://127.0.0.1:8787/__scheduled?cron=0+*+*+*+*"`.
