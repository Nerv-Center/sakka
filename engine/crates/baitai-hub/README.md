# baitai-hub

A standalone media-encoding **job hub**. It owns a queue of encode/render jobs,
hands them to stateless **workers** over HTTP/JSON, and tracks their status — so
encoding runs on separate machines from the app that needs it.

It is the scale-out half of Sakka's media pipeline. Sakka can encode in-process
(the default), or — when a hub is configured — submit jobs to the hub and let a
fleet of workers do the CPU/GPU work. **Both modes coexist:** unset the hub
config and Sakka stays fully self-contained.

```
            submit job                    claim job
  ┌────────┐  (HTTP)   ┌─────────────┐   (HTTP)    ┌────────┐
  │ Sakka  │──────────▶│  baitai-hub │◀────────────│ worker │
  │        │           │  (queue +   │  report     │ (ffmpeg│
  │        │           │   status)   │  progress   │  cjxl  │
  └───┬────┘           └─────────────┘             │  …)    │
      │                                            └───┬────┘
      │   GET source / PUT variant (capability URL)    │
      └────────────────────────────────────────────────┘
              the byte plane — bytes never touch the hub
```

## The two planes

- **Job plane** (Sakka ⇄ hub ⇄ worker): JSON only — job specs, claims, progress,
  status. This is all the hub stores.
- **Byte plane** (worker ⇄ Sakka): the actual media bytes. The hub never sees
  them. Sakka mints a short-lived, single-path **capability URL** per job (one to
  read the source, one to write each output); the worker uses those URLs to fetch
  and push bytes directly against Sakka's `/media-cap/{cap}` endpoint. The cap is
  the authorization — it is scoped to exactly one path + one operation, signed
  with Sakka's secret. The hub only *relays* these URLs; it cannot mint them.

## Keys and roles

The hub authenticates every request with a bearer API key bound to one role:

| Role     | Held by | Can |
|----------|---------|-----|
| `submit` | Sakka   | `POST /v1/jobs`, read job status |
| `worker` | workers | claim jobs, report progress/complete/fail (rate-limited per key) |
| `admin`  | Sakka   | list the queue, retry/cancel jobs, stream the live event SSE |

Mint a key (the raw `bk_…` value is printed **once** — only its hash is stored):

```sh
baitai-hub keys create --role submit --label sakka  --db baitai-hub.db
baitai-hub keys create --role admin  --label sakka  --db baitai-hub.db
baitai-hub keys create --role worker --label farm-1 --db baitai-hub.db
```

## Running the hub

```sh
baitai-hub serve --db baitai-hub.db --bind 0.0.0.0:4500
```

| Flag    | Env              | Default            |
|---------|------------------|--------------------|
| `--db`  | `BAITAI_HUB_DB`  | `baitai-hub.db`    |
| `--bind`| `BAITAI_HUB_BIND`| `127.0.0.1:4500`   |

The sqlite DB is created on first run. The hub holds job metadata, key hashes,
and short-lived media capability URLs. It stores no media bytes.

The hub retains the latest 1,000 completed, failed, or canceled jobs per submit
key. Later terminal transitions remove older terminal rows for that key; pending
and processing jobs are retained. Status requests for removed jobs return 404.

## Pointing Sakka at the hub

Set three environment variables on the Sakka server, then restart it:

```sh
export BAITAI_HUB_URL=http://hub-host:4500     # the hub's base URL
export BAITAI_SUBMIT_KEY=bk_…                  # the submit-role key
export BAITAI_ADMIN_KEY=bk_…                   # the admin-role key
```

When **all** of `BAITAI_HUB_URL` + `BAITAI_SUBMIT_KEY` are set, new encode jobs go
to the hub (with absolute capability URLs) instead of Sakka's in-tree queue.
`BAITAI_ADMIN_KEY` additionally makes Sakka's admin queue UI (list / retry /
cancel / live progress) act on the hub. Leave them unset for the in-tree default.

**`base_url` must be a hostname the workers can reach.** Capability URLs are
minted as `{base_url}/api/media-cap/{cap}`, so a worker on another machine has to
be able to resolve and reach `base_url`. Use a real hostname (e.g.
`http://sakka.lan:4444` or `https://sakka.example.com`) — `base_url` cannot be a
bare IP literal (WebAuthn's RP-ID rule rejects those).

## Running a worker

The worker binary is `baitai` (in the sibling `baitai` crate):

```sh
baitai --sakka-url http://hub-host:4500 \
  --media-url https://sakka.example.com/api --token bk_…
```

- `--sakka-url` (env `SAKKA_URL`) is the **job-source base**: the hub's URL in
  cutover mode, or Sakka's `…/api` when talking to Sakka directly (in-tree).
- `--media-url` (env `BAITAI_MEDIA_URL`) is the trusted Sakka media API base in
  hub mode. Absolute capability URLs must point to its `/media-cap/` route.
  The worker refuses absolute job URLs if this is omitted.
- `--token` (env `SAKKA_BAITAI_TOKEN`) is the **worker auth token**: a hub
  `worker`-role key (`bk_…`) in cutover mode, or a Sakka `baitai`-scoped API token
  in-tree. (The `SAKKA_…` env name is historical; in cutover mode it carries the
  hub worker key.)
- `--jobs N` sets concurrent encode threads (default 2); `--poll-interval S` the
  idle poll gap (default 5s).

A worker advertises which kinds it supports (image/video today) and only claims
those. Run as many workers as you have capacity for — each claims independently.
Upgrade workers with the hub: updated hub versions require a per-claim token on
progress, completion and failure requests.

## End-to-end smoke test (one box)

```sh
# 1. hub + keys
baitai-hub keys create --role submit --label s --db hub.db   # → SUBMIT
baitai-hub keys create --role admin  --label s --db hub.db   # → ADMIN
baitai-hub keys create --role worker --label w --db hub.db   # → WORKER
baitai-hub serve --db hub.db --bind 127.0.0.1:4500 &

# 2. Sakka, pointed at the hub (base_url must be a hostname, e.g. localhost)
BAITAI_HUB_URL=http://127.0.0.1:4500 \
BAITAI_SUBMIT_KEY=$SUBMIT BAITAI_ADMIN_KEY=$ADMIN \
  sakka serve --port 4444 &

# 3. a worker
baitai --sakka-url http://127.0.0.1:4500 \
  --media-url http://localhost:4444/api --token $WORKER &

# Upload an image in Sakka (with an encode format enabled) → the job appears in
# the admin "Encoder Queue", the worker encodes it, and the variant lands back in
# Sakka's media. The queue updates live via the hub→Sakka event relay.
```

## Security notes

- Workers run external encoders on attacker-influenceable inputs — treat a worker
  as an **untrusted, network-reachable compute node**. Isolate it (separate host /
  container / user); OS-level sandboxing of the encode subprocess is a known
  follow-up.
- The hub is the queue's control plane. Expose it only to Sakka and the workers,
  not the public internet. The byte plane stays on Sakka; the hub holds no media.
- Capability URLs are short-lived and scoped to one path + one op. They are
  bearer credentials for that one path while valid — don't log them.
