# sakka-convert

Standalone media encoder worker for Sakka. Polls a Sakka instance over HTTP
for AVIF/JXL conversion jobs, encodes them using the built-in `sakka-media`
encoders, and uploads the produced variants back. It never touches Sakka's
database or storage directly — pure HTTP over the versioned `/api/v1/convert`
contract, authenticated with a `convert`-scoped API token.

If no worker is running, heavy variants (AVIF, JXL) simply wait in the queue;
Sakka itself only ever produces WebP inline.

## Architecture

```
         Upload
            │
            ▼
    ┌───────────────┐          ┌─────────────────────┐
    │ Sakka server  │◄─────────│  sakka-convert      │
    │               │  HTTP    │  (this binary)      │
    │ WebP inline   │◄─────────│                     │
    │ AVIF/JXL      │  poll +  │  sakka-media        │
    │ → job queue   │  encode  │  encoders inside    │
    └───────────────┘          └─────────────────────┘
```

**No-DB / no-storage invariant.** The worker holds no credentials to Sakka's
database or backing storage. It authenticates with a single `convert`-scoped
API token that is only valid on the `/api/v1/convert/*` endpoints. It cannot
read or write arbitrary paths — variant upload destinations are derived
server-side from the job record; the worker only supplies the bytes.

## Requirements

- **AVIF:** `avifenc` (from [libavif](https://github.com/AOMediaCodec/libavif))
  must be on `PATH`. AVIF jobs will fail without it.
- **JXL:** prefers the optional `cjxl` (libjxl) CLI if on `PATH`, with a
  pure-Rust `zune-jpegxl` fallback — so JXL works with no external dependency,
  but installing `cjxl` yields better output.
- **Video transcoding:** not supported in this version. Video jobs will be
  rejected with an error; they will be retried up to three times and then
  marked `failed`.

## Building

```sh
cargo build -p sakka-convert --release
# binary at: target/release/sakka-convert
```

Or run directly from the workspace during development:

```sh
cargo run -p sakka-convert -- --sakka-url http://localhost:4444/api --token <convert-token>
```

## Minting a convert token

Only admins can mint `convert`-scoped tokens. Use your admin session cookie
or an existing admin API token:

```sh
curl -X POST http://localhost:4444/api/auth/tokens \
  -H 'content-type: application/json' \
  --cookie 'sakka_session=<your-session-cookie>' \
  -d '{"name":"local-encoder","scope":"convert"}'
```

Copy the raw `token` value from the response — Sakka stores only the hash, so
you cannot retrieve it again.

You can also mint one through the Sakka admin UI under **Settings → API
Tokens** once that surface is wired for scope selection.

## Running the worker

```sh
sakka-convert \
  --sakka-url http://HOST:PORT/api \
  --token <convert-scoped-token> \
  --jobs 2 \
  --poll-interval 5
```

The worker spawns `--jobs` threads. Each thread independently polls for the
next claimable job, encodes it, and reports progress/completion back.

## Flags

| Flag              | Env var                | Default | Description                                             |
|-------------------|------------------------|---------|---------------------------------------------------------|
| `--sakka-url`     | `SAKKA_URL`            | —       | API base URL. Job paths are joined onto this.           |
| `--token`         | `SAKKA_CONVERT_TOKEN`  | —       | A `convert`-scoped API token (required).                |
| `--jobs`          | —                      | `2`     | Number of concurrent encode threads.                    |
| `--poll-interval` | —                      | `5`     | Seconds to wait between polls when the queue is empty.  |

Both `--sakka-url` and `--token` are required; there is no default.

## Lease and retry

A claimed job holds a 10-minute lease, renewed on each progress report.  If
the worker process dies mid-encode, the lease expires and another worker
(or the same one on restart) reclaims the job. After three failed attempts
the job is marked terminal `failed` and is not retried automatically.

## Local smoke test (manual)

This requires `avifenc` on your PATH and a running Sakka dev server.

```sh
# 1. Start Sakka in dev mode
python devrun.py

# 2. In the Sakka admin UI:
#    Settings > Media > enable AVIF (and optionally JXL).

# 3. Mint a convert token (admin session required)
curl -X POST http://localhost:4444/api/auth/tokens \
  -H 'content-type: application/json' \
  --cookie 'sakka_session=<your-session-cookie>' \
  -d '{"name":"local-encoder","scope":"convert"}'
# -> copy the returned "token" value

# 4. Start the worker
cargo run -p sakka-convert -- \
  --sakka-url http://localhost:4444/api \
  --token <token-from-step-3> \
  --jobs 1 \
  --poll-interval 2

# 5. Upload a JPG or PNG in the Sakka media UI (or via the API).

# Expected results:
#   - WebP variant appears immediately (produced inline by the server).
#   - Worker logs: "job N (avif) done" (and "job N (jxl) done" if JXL enabled).
#   - Under the media backend storage, a .variants/<name>.avif (and .jxl)
#     file appears alongside the original.
#   - The main Sakka server process shows no CPU spike from heavy encoding.
```

If `avifenc` is not on PATH, AVIF jobs will fail immediately (the worker logs
the error and they are requeued up to three times). JXL jobs will succeed
without any external tool.

## What is NOT in this version

- **Video transcoding** — `VideoKind` is present in the wire contract but
  the worker rejects video jobs. Video support is planned for Increment 2.
- **Admin queue page** — the `convert_jobs` table is queryable but no UI
  surfaces it yet.
- **Content negotiation** — the server always serves the original; browsers
  receive AVIF/JXL based on their own Accept header handling once the variant
  exists (future work).
