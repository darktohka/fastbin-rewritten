# fastbin rewritten

Painless, self-hosted, modern alternative to [Hastebin](https://hastebin.com/).

fastbin is a small pastebin: paste code or text, get a link, share it. The
backend is a single Rust binary (Axum); the frontend is a static Vite build that
the same binary serves. Five storage backends are supported, pastes can expire,
and pastes can be password-protected with end-to-end client-side encryption.

## Features

- [Monaco](https://microsoft.github.io/monaco-editor/) editor with syntax
  highlighting for 44 languages (the same editor as VS Code), plus a plain
  textarea on mobile.
- Haste-compatible API (plain-text upload, `/documents` and `/raw/<key>`).
- Optional author name shown on the paste.
- Optional expiry: 1 hour, 6 hours, 12 hours, 1 day, 3 days, 1 week, 1 month.
- Optional password protection. The browser encrypts the paste with
  AES-256-GCM before uploading; the server only ever stores ciphertext.
- Optional proof-of-work captcha ([`pow-captcha`](https://crates.io/crates/pow-captcha-axum)),
  disabled by default and solved in a Web Worker.
- Delete links (shown once, in memory only) and **Clone** / **Raw** views.
- Static frontend served from `dist/` with hashed, immutable assets and
  `no-cache` revalidation for `index.html`.
- One static musl binary in a `scratch` image, with the CA bundle needed by
  platform TLS verification.

## Quick start

### Docker

```bash
cp .env.example .env      # set SERVER_SECRET (and storage credentials)
docker build -t fastbin .
docker run --rm -p 3000:3000 \
  --env-file .env \
  -v "$PWD/storage:/app/storage" \
  -v "$PWD/logs:/logs" \
  fastbin
```

The image runs as `65534:65534`, so the bind-mounted `storage` and `logs`
directories must be writable by that user. The frontend build output (`dist/`)
and the binary are both baked into the image; nothing is embedded in the binary
and no external CDN is used at runtime.

### Local development

Requirements: Rust (edition 2024, 1.88+) and [Bun](https://bun.sh) 1.4+.

```bash
# 1. frontend
cd frontend
bun install
bun run build         # writes ../dist (hashed assets)

# 2. backend
cd ..
cp .env.example .env  # set SERVER_SECRET at minimum
set -a; . ./.env; set +a
cargo run --release
```

Open <http://localhost:3000>. For frontend work, `cd frontend && bun run dev` runs
the Vite dev server on port 5173 and proxies `/api`, `/captcha`, `/raw` and
`/documents` to `http://localhost:3000`.

The server reads its configuration from the process environment (no `.env`
loader). Use `--env-file` with Docker, `EnvironmentFile=` with systemd, or
`set -a; . ./.env; set +a` in a shell.

## Configuration

| Variable | Default | Description |
| --- | --- | --- |
| `PORT` | `3000` | Listen port. |
| `BIND_ADDR` | `0.0.0.0` | Listen address. |
| `DIST_DIR` | `./dist` | Frontend build directory. |
| `LOG_DIR` | `./logs` | Directory for daily `YYYY-MM-DD.log` files. Logs also go to stdout. |
| `SERVER_SECRET` | *(required)* | HMAC key for delete links. Changing it invalidates old delete links. |
| `LIMITS_MAX_BODY_LENGTH` | `500000` | Maximum snippet length in characters. |
| `LIMITS_MAX_PAYLOAD_SIZE` | `10mb` | Maximum request body size (`b`/`kb`/`mb`/`gb`, binary multiples). |
| `ABUSE_REPORT_EMAIL` | — | Address substituted for `[ABUSE_REPORT_EMAIL]` on the About page. |
| `ABOUT_FILE` | `./README.md` | Markdown file served by `GET /api/about`. |
| `STORAGE_STRATEGY` | `file` | `file`, `s3`, `r2`, `firebase` or `vercel-blob`. |

Storage-specific variables are listed in [Storage strategies](#storage-strategies)
and in [`.env.example`](.env.example).

## Storage strategies

All backends store a small JSON envelope per snippet (contents or ciphertext,
author, timestamps, crypto parameters), so every strategy exposes the same
behaviour. Remote clients share one `reqwest` HTTP client and implement only the
four operations they need — there are no cloud SDKs.

### `file`

Snippets are files under `FILE_STORAGE_LOCATION` (default `./storage`). Keys are
an 8-character lowercase alphanumeric string; the backend additionally rejects
anything outside `[a-z0-9]{1,64}`, so no path traversal is possible.

### `s3`

Set `S3_ENDPOINT`, `S3_REGION`, `S3_ACCESS_KEY_ID`, `S3_SECRET_ACCESS_KEY` and
`S3_BUCKET_NAME`. Path-style requests are signed with AWS Signature Version 4
(`host`, `x-amz-content-sha256`, `x-amz-date`, and `content-type` on upload).
`S3_PUBLIC_BASE_URL` is accepted for compatibility with older configuration but
is not used by the API.

### `r2`

Cloudflare R2 reuses the S3 client with region `auto` and the endpoint
`https://<R2_ACCOUNT_ID>.r2.cloudflarestorage.com`. Set `R2_ACCOUNT_ID`,
`R2_ACCESS_KEY_ID`, `R2_SECRET_ACCESS_KEY` and `R2_BUCKET_NAME`.
`R2_PUBLIC_BASE_URL` is accepted but unused.

### `firebase`

Firebase Storage is a Google Cloud Storage bucket. The backend signs an RS256
service-account JWT, exchanges it at the token URI from the service-account
JSON, caches the access token, and uses the GCS JSON API. Set:

- `FIREBASE_SERVICE_ACCOUNT` — the full service-account JSON on one line;
- `FIREBASE_BUCKET` — the bucket name, with or without `.appspot.com`
  (a bare name gets `.appspot.com` appended; names containing a dot are used
  as-is, which also supports `<project>.firebasestorage.app`).

### `vercel-blob`

Set `BLOB_READ_WRITE_TOKEN` and optionally `BLOB_ACCESS` (`public` default, or
`private`). The store id is parsed from the token; `BLOB_STORE_ID` can be set
explicitly if your token is an OIDC-style token. Uploads go through the Vercel
Blob API (`x-api-version: 13`), reads go through the store host with a Bearer
token, and deletes send the full blob URL.

## Password-protected pastes

When a password is entered in the composer, the browser:

1. derives a 256-bit key with PBKDF2-SHA256 (210,000 iterations, 16-byte random
   salt);
2. encrypts the paste with AES-256-GCM (12-byte random IV);
3. uploads only the base64 ciphertext plus `{alg, kdf, salt, iv, iterations}`.

The password is never sent to the server, never placed in the URL, and never
stored. A lost password cannot be recovered. The server stores the ciphertext as
received and returns it unchanged; only the browser decrypts it after the viewer
enters the password. `GET /raw/<key>` responds `403 This snippet is password
protected.` for encrypted pastes, and cloning requires unlocking first (the
decrypted text is cached in memory for the current tab only).

Serve the site over HTTPS: the password travels from the keyboard to the
browser's WebCrypto implementation, and the link and password should be shared
through separate channels.

## Abuse report

If you find content that violates your or someone else's rights, privacy, or is
otherwise abusive or illegal, please report it to the maintainer of this
fastbin server: **[ABUSE_REPORT_EMAIL]**.

`ABUSE_REPORT_EMAIL` is substituted on the About page at startup; when it is
unset, the page shows `[EMAIL NOT PROVIDED]`.

## Expiry

Choose an expiry in the composer. The server stores `expiresAt` (epoch
milliseconds) in the envelope and lazily deletes expired snippets on read; a
concurrent or repeated read still sees `404`. The accepted values are exactly
the ones advertised by `GET /api/config`.

## Captcha

The captcha is enabled by default. Disable it with `CAPTCHA_ENABLED=false`:

| Variable | Default | Description |
| --- | --- | --- |
| `CAPTCHA_ENABLED` | `true` | Require a proof-of-work token for uploads. |
| `CAPTCHA_COUNT` | `50` | Number of puzzles per challenge. |
| `CAPTCHA_SIZE` | `32` | Salt length in hex characters. |
| `CAPTCHA_DIFFICULTY` | `4` | Leading hex characters each hash must match. |
| `CAPTCHA_TOKEN_TTL_SECONDS` | `1200` | Lifetime of a redeemed token. |

The server mounts the `pow-captcha-axum` routes at `/captcha` (memory store) and
consumes tokens directly in-process. The frontend uses
[`pow-captcha-react`](https://www.npmjs.com/package/pow-captcha-react), which
solves the challenge in Web Workers and sends the token in the
`X-Captcha-Token` header. Tokens are single-use and scoped to the site origin
(Referer/Origin), so a reverse proxy must preserve those headers.

Haste clients can still upload plain text, but they cannot solve the challenge;
when the captcha is enabled they must send a valid `X-Captcha-Token`.

## HTTP API

| Method | Path | Description |
| --- | --- | --- |
| `GET` | `/healthz` | `{"ok":true}`. |
| `GET` | `/api/config` | Version, captcha settings, limits and expiry options. |
| `GET` | `/api/about` | About-page Markdown (`readme` field). |
| `POST` | `/api/documents` | Create a snippet. JSON or plain text. |
| `GET` | `/api/documents/{key}` | Snippet JSON. |
| `GET` | `/api/documents/{key}/raw` | Plain text contents. |
| `GET` | `/api/delete/{secret}` | Validate a delete link. |
| `DELETE` | `/api/delete/{secret}` | Delete the snippet. |
| `POST` | `/documents` | Haste-compatible alias of the create endpoint. |
| `GET` | `/documents/{key}` | Haste-compatible alias of the JSON endpoint. |
| `GET` | `/raw/{key}` | Haste-compatible alias of the raw endpoint. |

Create with JSON:

```bash
curl -s -X POST http://localhost:3000/api/documents \
  -H 'content-type: application/json' \
  -d '{"contents":"hello","author":"alice","expiresIn":3600}'
# {"ok":true,"key":"d6nf3g0y","secret":"d6nf3g0y.<sig>","expiresAt":1797770568295}
```

Create with plain text (Haste clients):

```bash
printf 'hello' | curl -s -X POST http://localhost:3000/documents \
  -H 'content-type: text/plain' --data-binary @-
```

`GET /api/documents/{key}` returns
`{"ok":true,"contents":"…","encrypted":false,"author":null,"createdAt":…,"expiresAt":null}`.
For encrypted pastes, `contents` is the base64 ciphertext and `crypto` carries
the KDF parameters.

## Notes on the implementation

- **Backend**: Axum 0.8 on Tokio, `reqwest` 0.13 (rustls + `aws-lc-rs` +
  platform certificate verification), `aws-lc-rs` for HMAC-SHA256 (delete
  tokens, SigV4) and RS256 (Firebase), `pow-captcha-axum` for the captcha.
  SigV4, the GCS JSON API and the Vercel Blob API are implemented directly
  instead of pulling in `aws-sdk-s3`, `google-cloud-*` or `firebase-admin`; the
  whole dependency tree is ~165 crates, versus ~199 for `aws-sdk-s3` alone.
- **Frontend**: Vite 8 + React 19.3 + Tailwind CSS v4, installed and built with
  Bun, `wouter` for routing, Radix primitives, Sonner toasts, Monaco bundled
  locally with its workers (no CDN), and `pow-captcha-react` for the solver
  worker. The composer is a floating overlay at the bottom center of the editor
  and reserves no page space.
- **Caching**: `/assets/*` is served with
  `Cache-Control: public, max-age=31536000, immutable`; `index.html` and other
  root files use `no-cache`. `ServeDir` keeps ETag/Last-Modified support.
- **Release build**: `opt-level = 3`, thin LTO, `codegen-units = 1` and stripped
  symbols, with optimization also enabled for build scripts and proc macros
  (`[profile.release.build-override]`). The scratch image is ~8 MB.
- **Logs**: stdout plus a daily file in `LOG_DIR` named `YYYY-MM-DD.log`.
- **Shutdown**: SIGINT and SIGTERM trigger a graceful shutdown.
- **Captcha store**: in-memory, so tokens are lost on restart. This is fine for
  a single-instance deployment; the crate also offers SQLite/Postgres backends
  if you need persistence.

## Development and testing

```bash
cargo fmt --check
cargo clippy --all-targets
cargo test --all-targets          # unit + API + storage mock integration tests

cd frontend
bun install --frozen-lockfile
bun run typecheck
bun run lint
bun run build                     # Vite production build
```

The backend tests cover the API roundtrip, validation limits, expiry cleanup,
encrypted pastes, delete tokens, captcha challenge/redeem/consume with
single-use tokens, static caching and SPA fallback. The storage tests run the
same create/exists/read/delete roundtrip against local mock S3 (and R2), GCS and
Vercel Blob servers, so no cloud credentials are needed.

## License

MIT.
