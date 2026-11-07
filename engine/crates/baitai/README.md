# baitai

Standalone media encoder worker for Sakka. Polls a Sakka instance over HTTP
for AVIF/JXL/video encoding jobs, encodes them using the built-in `sakka-media`
encoders, and uploads the produced variants back. It never touches Sakka's
database or storage directly — pure HTTP over the versioned `/api/v1/baitai`
contract, authenticated with a `baitai`-scoped API token.

If no worker is running, heavy variants (AVIF, JXL, video) simply wait in the queue;
Sakka itself only ever produces WebP inline.

## Architecture

```
         Upload
            │
            ▼
    ┌───────────────┐          ┌─────────────────────┐
    │ Sakka server  │◄─────────│  baitai             │
    │               │  HTTP    │  (this binary)      │
    │ WebP inline   │◄─────────│                     │
    │ AVIF/JXL      │  poll +  │  sakka-media        │
    │ → job queue   │  encode  │  encoders inside    │
    └───────────────┘          └─────────────────────┘
```

**No-DB / no-storage invariant.** The worker holds no credentials to Sakka's
database or backing storage. It authenticates with a single `baitai`-scoped
API token that is only valid on the `/api/v1/baitai/*` endpoints. It cannot
read or write arbitrary paths — variant upload destinations are derived
server-side from the job record; the worker only supplies the bytes.

## Requirements

- **AVIF:** `avifenc` (from [libavif](https://github.com/AOMediaCodec/libavif))
  must be on `PATH`. AVIF jobs will fail without it.
- **JXL:** prefers the optional `cjxl` (libjxl) CLI if on `PATH`, with a
  pure-Rust `zune-jpegxl` fallback — so JXL works with no external dependency,
  but installing `cjxl` yields better output.
- **Video transcoding:** `ffmpeg` must be on `PATH`. Video jobs normalize the
  source to a web-safe MP4/H.264 baseline, optimize at a configurable CRF,
  optionally emit an AV1 variant, and optionally cap resolution. Without
  `ffmpeg`, video jobs fail (retried up to three times, then marked `failed`).

## Building

```sh
cargo build -p baitai --release
# binary at: target/release/baitai
```

Or run directly from the workspace during development:

```sh
cargo run -p baitai -- --sakka-url http://localhost:4444/api --token <baitai-token>
```

## Minting a baitai token

Only admins can mint `baitai`-scoped tokens. Use your admin session cookie
or an existing admin API token:

```sh
curl -X POST http://localhost:4444/api/auth/tokens \
  -H 'content-type: application/json' \
  --cookie 'sakka_session=<your-session-cookie>' \
  -d '{"name":"local-encoder","scope":"baitai"}'
```

Copy the raw `token` value from the response — Sakka stores only the hash, so
you cannot retrieve it again.

You can also mint one through the Sakka admin UI under **Settings → API
Tokens** once that surface is wired for scope selection.

## Running the worker

```sh
baitai \
  --sakka-url http://HOST:PORT/api \
  --token <baitai-scoped-token> \
  --jobs 2 \
  --poll-interval 5
```

The worker spawns `--jobs` threads. Each thread independently polls for the
next claimable job, encodes it, and reports progress/completion back.

## Flags

| Flag              | Env var                | Default | Description                                             |
|-------------------|------------------------|---------|---------------------------------------------------------|
| `--sakka-url`     | `SAKKA_URL`            | —       | API base URL. Job paths are joined onto this.           |
| `--media-url`     | `BAITAI_MEDIA_URL`     | —       | Trusted Sakka media API base for hub mode capability URLs. |
| `--token`         | `SAKKA_BAITAI_TOKEN`   | —       | A `baitai`-scoped API token (required).                 |
| `--jobs`          | —                      | `2`     | Number of concurrent encode threads.                    |
| `--poll-interval` | —                      | `5`     | Seconds to wait between polls when the queue is empty.  |

Both `--sakka-url` and `--token` are required; there is no default.
Updated servers require the claim token sent by this worker on job state changes;
upgrade workers with the hub or Sakka server.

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

# 3. Mint a baitai token (admin session required)
curl -X POST http://localhost:4444/api/auth/tokens \
  -H 'content-type: application/json' \
  --cookie 'sakka_session=<your-session-cookie>' \
  -d '{"name":"local-encoder","scope":"baitai"}'
# -> copy the returned "token" value

# 4. Start the worker
cargo run -p baitai -- \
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

- **Admin queue page** — the `baitai_jobs` table is queryable but no UI
  surfaces it yet.
- **Content negotiation** — the server always serves the original; browsers
  receive AVIF/JXL based on their own Accept header handling once the variant
  exists (future work).
