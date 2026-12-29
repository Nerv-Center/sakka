"""Measure admin requests during cold builds on a disposable Linux site.

Run from the checkout being measured:
    python3 scripts/_bench_build_lock.py BINARY NEW_SCRATCH_DIRECTORY SEED_DIRECTORY

The seed contains only scaffold and synthetic sources. The first run verifies
the fixture and seals it. Later runs verify the seal and use a separate copy.
Results are written to measurements.jsonl as each request or stage completes.
Set SAKKA_BENCH_REVISION, SAKKA_BENCH_TOOLCHAIN, and SAKKA_BENCH_SCHEDULER
to identify the binary build, especially when it came from another checkout.
Set SAKKA_BENCH_MANAGED_SUBSET=1 on the comparison run if the first run used
the five sequential and ten concurrent operation limits.
"""
from __future__ import annotations

import argparse
import hashlib
import http.client
import json
import os
import secrets
import shutil
import signal
import socket
import sqlite3
import stat
import statistics
import subprocess
import sys
import threading
import time
import uuid
from collections import Counter
from concurrent.futures import ThreadPoolExecutor, as_completed
from contextlib import closing, contextmanager
from dataclasses import dataclass, field
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SPACE = "example"
POST_COUNT = 1141
SEED_FORMAT = "sakka-build-lock-seed-1"
ROUND_LIMIT = 15 * 60
MANAGED_LIMIT = 30 * 60
SLOW_MANAGED = 60
READ_TIMEOUT = 45
WRITE_TIMEOUT = 90
PENDING = {"queued", "building"}
TERMINAL = {"succeeded", "failed", "interrupted"}
PROBES = {
    "health": ("/api/health", False),
    "me": ("/api/auth/me", True),
    "deletions": ("/api/spaces/example/category-deletions", True),
    "categories": ("/api/spaces/example/categories", True),
    "homepage": ("/", False),
}
LOG_LINES = {
    "restarts": b"Public content changed during the build; building again",
    "failed_rounds": b"Rebuild failed:",
    "per_caller_errors": b"Background rebuild failed:",
}


def reject_symlinks(path: Path) -> None:
    for component in (path, *path.parents):
        if component.is_symlink() or getattr(component, "is_junction", lambda: False)():
            raise ValueError(f"linked path refused: {component}")
        if component.exists() and not component.is_dir() and component != path:
            raise ValueError(f"non-directory path component: {component}")


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        while chunk := source.read(1024 * 1024):
            digest.update(chunk)
    return digest.hexdigest()


def source_manifest(site: Path) -> dict[str, str]:
    reject_symlinks(site)
    if not site.is_dir():
        raise ValueError("the seed site is missing")
    manifest = {}
    for path in sorted(site.rglob("*")):
        mode = path.lstat().st_mode
        name = path.relative_to(site).as_posix()
        if stat.S_ISDIR(mode) and not getattr(path, "is_junction", lambda: False)():
            manifest[name] = "directory"
        elif stat.S_ISREG(mode) and path.stat().st_nlink == 1:
            manifest[name] = sha256_file(path)
        else:
            raise ValueError(f"non-regular seed entry refused: {name}")
    return manifest


def synthetic_post(index: int) -> bytes:
    title = f"Build Lock Seed {index}"
    return f'---\ntitle = "{title}"\ndate = "2026-02-19"\n---\n\n= {title}\n\nContent.\n'.encode()


def prepare_seed(seed: Path) -> tuple[dict, bool]:
    reject_symlinks(seed)
    scaffold = ROOT / "engine" / "scaffold"
    files = source_manifest(scaffold)
    category_name = f"content/{SPACE}/build-lock-seed"
    category_config = b'name = "Build Lock Seed"\n'
    files[category_name] = "directory"
    files[f"{category_name}/_category.toml"] = hashlib.sha256(category_config).hexdigest()
    files.update({f"{category_name}/seed-{i}.typ": hashlib.sha256(synthetic_post(i)).hexdigest()
                  for i in range(1, POST_COUNT)})
    expected = {"format": SEED_FORMAT, "published_posts": POST_COUNT, "files": files}
    manifest_path = seed / "manifest.json"
    if seed.exists():
        reject_symlinks(manifest_path)
        if not seed.is_dir() or {p.name for p in seed.iterdir()} != {"manifest.json", "site"}:
            raise ValueError("the seed is not a closed benchmark fixture")
        if (not stat.S_ISREG(manifest_path.lstat().st_mode) or manifest_path.stat().st_nlink != 1
                or manifest_path.stat().st_size > 512_000):
            raise ValueError("invalid seed manifest")
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        if manifest != expected or source_manifest(seed / "site") != files:
            raise ValueError("the seed provenance or contents do not match")
        return manifest, False

    seed.mkdir()
    site = seed / "site"
    shutil.copytree(scaffold, site, symlinks=True)
    category = site / category_name
    category.mkdir()
    (category / "_category.toml").write_bytes(category_config)
    for index in range(1, POST_COUNT):
        (category / f"seed-{index}.typ").write_bytes(synthetic_post(index))
    return expected, True


def reset_caches(site: Path) -> None:
    for name in (".sakka-cache", ".sakka-cards"):
        reject_symlinks(site / name)
    (site / ".sakka-cache").unlink(missing_ok=True)
    cards = site / ".sakka-cards"
    if cards.exists():
        shutil.rmtree(cards)


def classify_outcomes(legacy: list[dict], managed: list[dict]) -> dict[str, int]:
    return {
        "saved_after_timeout": sum(r["status"] in {408, 504, "timeout"} and r["stored"] for r in legacy),
        "saved_after_error": sum(r["status"] != 200 and r["stored"] for r in legacy),
        "reported_success_missing": sum(r["status"] == 200 and not r["stored"] for r in legacy),
        "legacy_storage_disagreements": sum((r["exists_api"] == 200) != r["stored"] for r in legacy),
        "managed_reported_success_missing": sum(r["end"] == "succeeded" and not r["stored"] for r in managed),
        "terminal_failures": sum(r["end"] in TERMINAL - {"succeeded"} for r in managed),
        "durable_terminal_failures": sum(r.get("end_db") in TERMINAL - {"succeeded"} for r in managed),
        "unfinished": sum(r["end"] == "unfinished" for r in managed),
    }


class Results:
    def __init__(self, path: Path):
        self.path = path
        self.started = time.monotonic()
        self.lock = threading.Lock()

    def elapsed(self) -> float:
        return round(time.monotonic() - self.started, 3)

    def record(self, event: str, **fields: object) -> None:
        with self.lock, self.path.open("a", encoding="utf-8") as output:
            print(json.dumps({"event": event, "at_s": self.elapsed(), **fields}), file=output)
        if event != "request":
            print(event, json.dumps(fields), flush=True)


@dataclass(frozen=True)
class Reply:
    status: int | str
    seconds: float
    body: bytes = field(default=b"", repr=False)
    session: str = field(default="", repr=False)

    def json(self):
        return json.loads(self.body)

    def require(self, label: str, *statuses: int) -> Reply:
        if self.status not in statuses:
            raise RuntimeError(f"{label} returned {self.status}, expected {statuses}")
        return self


class Server:
    def __init__(self, port: int):
        self.port = port
        self.credentials = {"username": "bench_" + secrets.token_hex(6), "password": secrets.token_urlsafe(27)}
        self.counts = Counter()
        self.lock = threading.Lock()

    def call(self, method: str, path: str, session: str = "", body: object = None,
             timeout: float = READ_TIMEOUT, *, read_body: bool = True) -> Reply:
        started = time.monotonic()
        connection = http.client.HTTPConnection("127.0.0.1", self.port, timeout=timeout)
        headers = {"Host": f"localhost:{self.port}", "Origin": f"http://localhost:{self.port}"}
        if session:
            headers["Cookie"] = session
        data = None
        if body is not None:
            headers["Content-Type"] = "application/json"
            data = json.dumps(body).encode()
        try:
            connection.request(method, path, body=data, headers=headers)
            response = connection.getresponse()
            payload = response.read(2_000_001) if read_body else b""
            if len(payload) > 2_000_000:
                return Reply("response_too_large", round(time.monotonic() - started, 3))
            cookie = next((value.split(";", 1)[0] for name, value in response.getheaders()
                           if name.lower() == "set-cookie" and value.startswith("sakka_session=")), "")
            return Reply(response.status, round(time.monotonic() - started, 3), payload, cookie)
        except TimeoutError:
            return Reply("timeout", round(time.monotonic() - started, 3))
        except (OSError, http.client.HTTPException) as error:
            return Reply(type(error).__name__, round(time.monotonic() - started, 3))
        finally:
            connection.close()

    def login(self, timeout: float = WRITE_TIMEOUT) -> str:
        reply = self.call("POST", "/api/auth/login", body=self.credentials, timeout=timeout)
        reply.require("login", 200)
        if not reply.session or reply.session == "sakka_session=":
            raise RuntimeError("login did not return a session")
        return reply.session

    def log_counts(self) -> dict:
        with self.lock:
            return {key: self.counts[key] for key in LOG_LINES}

    def read_log(self, stream) -> None:
        # Keep only counts. Raw application output can contain private values.
        while line := stream.readline(16_384):
            with self.lock:
                self.counts.update(key for key, text in LOG_LINES.items() if text in line)


def listener_owned_by(pid: int, port: int) -> bool:
    proc = Path("/proc") / str(pid)
    if not proc.is_dir():
        return False
    sockets = set()
    try:
        for descriptor in (proc / "fd").iterdir():
            try:
                sockets.add(os.readlink(descriptor))
            except FileNotFoundError:
                continue
        with (proc / "net" / "tcp").open(encoding="ascii") as table:
            next(table)
            return any(
                row[1] == f"0100007F:{port:04X}" and row[3] == "0A" and f"socket:[{row[9]}]" in sockets
                for row in map(str.split, table)
            )
    except FileNotFoundError:
        return False


def wait_for_server(process: subprocess.Popen, server: Server) -> None:
    deadline = time.monotonic() + ROUND_LIMIT
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError(f"Sakka exited before readiness with status {process.returncode}")
        if listener_owned_by(process.pid, server.port):
            reply = server.call("GET", "/api/health", timeout=1)
            if reply.status == 200:
                return
        time.sleep(0.5)
    raise RuntimeError("the benchmark's Sakka server did not become ready in 15 minutes")


@contextmanager
def serve(binary: Path, site: Path, output: Path, results: Results):
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as reservation:
        reservation.bind(("127.0.0.1", 0))
        port = reservation.getsockname()[1]
        (site / "sakka.toml").write_text(
            f'title = "Build Lock Benchmark"\nbase_url = "http://localhost:{port}"\n'
            "[git]\nenabled = true\n\n[server]\ndev_mode = true\n",
            encoding="utf-8",
        )
    temp = output / "tmp"
    temp.mkdir()
    # Do not inherit external service endpoints, DB settings, or user Git configuration.
    env = {"PATH": os.defpath, "HOME": str(temp), "TMPDIR": str(temp), "XDG_CONFIG_HOME": str(temp),
           "LANG": "C.UTF-8", "GIT_CONFIG_NOSYSTEM": "1", "RUST_LOG": "info"}
    server = Server(port)
    start = time.monotonic()
    process = subprocess.Popen(
        [binary, "serve", "--bind", "127.0.0.1", "--port", str(port)], cwd=site, env=env,
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, start_new_session=True,
    )
    reader = threading.Thread(target=server.read_log, args=(process.stdout,), daemon=True)
    reader.start()
    try:
        results.record("server_started")
        wait_for_server(process, server)
        results.record("server_ready", startup_s=round(time.monotonic() - start, 3))
        yield server
    finally:
        if process.poll() is None:
            process.send_signal(signal.SIGINT)
            try:
                process.wait(timeout=15)
            except subprocess.TimeoutExpired:
                os.killpg(process.pid, signal.SIGKILL)
                process.wait()
        reader.join(timeout=5)
        process.stdout.close()
        results.record("server_stopped", status=process.returncode, log_counts=server.log_counts())


@contextmanager
def database(site: Path, mode: str = "ro"):
    uri = f"{(site / 'sakka.sqlite').as_uri()}?mode={mode}"
    with closing(sqlite3.connect(uri, uri=True, timeout=5)) as db, db:
        yield db


def verify_seed(server: Server, site: Path) -> None:
    with database(site) as db:
        actual = set(db.execute("SELECT category, slug FROM posts WHERE space = ? AND draft = 0 "
                                "AND visibility = 'public'", (SPACE,)))
    expected = {("general", "hello-world")} | {("build-lock-seed", f"seed-{i}") for i in range(1, POST_COUNT)}
    if actual != expected:
        raise RuntimeError(f"expected {POST_COUNT} seeded public posts in SQLite, found {len(actual)}")
    index = server.call("GET", "/search-index.json").require("public search index", 200).json()
    urls = {entry["url"].rstrip("/") for entry in index}
    base = f"http://localhost:{server.port}/blogs/{SPACE}"
    if len(index) != POST_COUNT or urls != {f"{base}/{category}/{slug}" for category, slug in expected}:
        raise RuntimeError(f"expected {POST_COUNT} seeded public posts in the search index, found {len(index)}")


def bootstrap(server: Server, site: Path) -> str:
    registered = server.call("POST", "/api/auth/register", body=server.credentials, timeout=WRITE_TIMEOUT)
    admin = registered.require("register fixture admin", 200, 201).json()["user"]["id"]
    session = server.login()
    with database(site, "rw") as db:
        db.execute("INSERT OR IGNORE INTO operator_permissions (user_id, assigned_at) "
                   "SELECT id, unixepoch() FROM users WHERE id = ? AND role = 'admin'", (admin,))
    server.call("PUT", f"/api/admin/spaces/{SPACE}/invite-policy", session, {"role_ceiling": "space-admin"}).require(
        "fixture invite policy", 200, 204)
    server.call("PUT", f"/api/admin/spaces/{SPACE}/permissions/{admin}", session, {"role": "space-admin"}).require(
        "fixture space permission", 200, 204)
    return session


def latency(seconds: list[float]) -> dict:
    return {
        "n": len(seconds),
        "median_s": statistics.median(seconds) if seconds else None,
        "max_s": max(seconds, default=None),
        "at_least_1s": sum(s >= 1 for s in seconds),
        "at_least_5s": sum(s >= 5 for s in seconds),
    }


def changed_counts(before: dict, after: dict) -> dict:
    return {key: after[key] - before[key] for key in before}


def sample_build(server: Server, site: Path, results: Results, session: str, name: str) -> None:
    reset_caches(site)
    writer = server.login() if name == "writer" else ""
    rows = []
    counts = server.log_counts()
    started = time.monotonic()
    deadline = started + ROUND_LIMIT
    results.record("cold_round_started", round=name)

    def request(probe: str, method: str, path: str, cookie: str = "", *, timeout: float = READ_TIMEOUT):
        begin = results.elapsed()
        reply = server.call(method, path, cookie, timeout=timeout)
        row = {"probe": probe, "status": reply.status, "took_s": reply.seconds, "started_s": begin}
        rows.append(row)
        results.record("request", round=name, **row)

    def hold_logout() -> None:
        try:
            cookie = server.login()
        except RuntimeError:
            results.record("request", round=name, probe="hold_login", status="failed")
            return
        request("hold_logout", "POST", "/api/auth/logout", cookie, timeout=WRITE_TIMEOUT)

    def probe_tick(pool: ThreadPoolExecutor) -> None:
        for probe, (path, auth) in PROBES.items():
            pool.submit(request, probe, "GET", path, session if auth else "")

    # A slow probe never delays the next tick. Separate worker pools leave space for
    # every one-second sample even when all reads or all hold logouts time out.
    with ThreadPoolExecutor(max_workers=len(PROBES) * (READ_TIMEOUT + 2)) as reads, \
            ThreadPoolExecutor(max_workers=WRITE_TIMEOUT + 2) as logouts:
        for second in range(5):
            probe_tick(reads)
            time.sleep(max(0, started + second + 1 - time.monotonic()))
        queued_at = time.monotonic()
        reply = server.call("POST", "/api/build", session, timeout=WRITE_TIMEOUT)
        results.record("build_requested", round=name, status=reply.status, took_s=reply.seconds)
        build = reply.require("request build", 202).json()["id"]
        build_path = f"/api/build/{build}"

        # Independently poll build status so a delayed status response cannot block sampling.
        started_build = threading.Event()
        ended_build = threading.Event()
        stop_polling = threading.Event()
        states = {}

        def watch_build() -> None:
            while not stop_polling.is_set() and time.monotonic() < deadline:
                status = server.call("GET", build_path, session, timeout=5)
                state = status.json()["status"] if status.status == 200 else None
                now = time.monotonic()
                if state == "building" and not started_build.is_set():
                    states["building_at"] = now
                    started_build.set()
                    results.record("build_status", round=name, status=state)
                if state in {"succeeded", "failed"}:
                    states.update(end=state, ended_at=now)
                    ended_build.set()
                    results.record("build_status", round=name, status=state)
                    return
                stop_polling.wait(0.5)

        watcher = reads.submit(watch_build)
        tick_at = time.monotonic()
        hold_at = tick_at
        try:
            while (now := time.monotonic()) < deadline:
                if ended_build.is_set() and now >= states["ended_at"] + 20:
                    break
                if now >= tick_at:
                    probe_tick(reads)
                    tick_at += 1
                if name == "holds" and now >= hold_at:
                    logouts.submit(hold_logout)
                    hold_at += 2
                if writer and started_build.is_set() and now >= states["building_at"] + 5:
                    logouts.submit(request, "writer_logout", "POST", "/api/auth/logout", writer,
                                   timeout=WRITE_TIMEOUT)
                    writer = ""
                time.sleep(0.05)
        finally:
            stop_polling.set()
            watcher.result()

    summary = {}
    expected_probes = list(PROBES)
    if name == "writer":
        expected_probes.append("writer_logout")
    if name == "holds":
        expected_probes.append("hold_logout")
    for probe in expected_probes:
        samples = [row for row in rows if row["probe"] == probe]
        summary[probe] = latency([row["took_s"] for row in samples]) | {
            "statuses": dict(Counter(str(row["status"]) for row in samples)),
        }
    results.record(
        "cold_round_finished", round=name, status=states.get("end", "unfinished"),
        build_s=round(states["ended_at"] - queued_at, 3) if ended_build.is_set() else None,
        observed_building_s=(round(states["ended_at"] - states["building_at"], 3)
                             if ended_build.is_set() and started_build.is_set() else None),
        probes=summary, missing_probes=[probe for probe in expected_probes if not summary[probe]["n"]],
        log_counts=changed_counts(counts, server.log_counts()),
    )
    if states.get("end") != "succeeded":
        raise RuntimeError(f"cold build {name} did not succeed")


def category(server: Server, session: str, name: str) -> str:
    reply = server.call("POST", f"/api/spaces/{SPACE}/categories", session, {"name": name}, WRITE_TIMEOUT)
    return reply.require("create fixture category", 200).json()["slug"]


def legacy_run(server: Server, site: Path, results: Results, session: str, name: str, width: int) -> None:
    counts = server.log_counts()
    started = time.monotonic()
    slug_prefix = category(server, session, name)
    url = f"/api/spaces/{SPACE}/{slug_prefix}/posts"
    results.record("legacy_started", run=name, count=120, parallel=width)

    def post(index: int) -> dict:
        slug = f"{slug_prefix}-{index}"
        title = f"{name} {index}"
        start = results.elapsed()
        reply = server.call("POST", url, session, {
            "title": title, "slug": slug, "body": f"= {title}\n\nContent.\n", "draft": False,
        }, WRITE_TIMEOUT)
        row = {"index": index, "status": reply.status, "took_s": reply.seconds, "started_s": start}
        results.record("request", run=name, probe="legacy_publish", **row)
        return row | {"slug": slug}

    with ThreadPoolExecutor(max_workers=width) as pool:
        rows = list(pool.map(post, range(1, 121)))
    publish_s = round(time.monotonic() - started, 3)
    time.sleep(5)

    def verify(row: dict) -> dict:
        slug = row["slug"]
        api = server.call("GET", f"{url}/{slug}", session, read_body=False)
        with database(site) as db:
            stored = db.execute(
                "SELECT 1 FROM posts WHERE space = ? AND category = ? AND slug = ? "
                "AND draft = 0 AND visibility = 'public'", (SPACE, slug_prefix, slug),
            ).fetchone()
        exists_file = (site / "content" / SPACE / slug_prefix / f"{slug}.typ").is_file()
        return row | {"exists_api": api.status, "exists_file": exists_file, "stored": bool(stored)}

    with ThreadPoolExecutor(max_workers=20) as pool:
        rows = list(pool.map(verify, rows))
    for row in rows:
        results.record("request", run=name, probe="legacy_verify", **row)
    results.record(
        "legacy_finished", run=name, publish_s=publish_s, latency=latency([r["took_s"] for r in rows]),
        statuses=dict(Counter(str(r["status"]) for r in rows)), stored=sum(r["stored"] for r in rows),
        file_storage_disagreements=sum(r["stored"] != r["exists_file"] for r in rows),
        counts=classify_outcomes(rows, []), log_counts=changed_counts(counts, server.log_counts()),
    )


def article(title: str) -> dict:
    return {
        "frontmatter": {"raw": "", "bodySeparator": ""},
        "body": f"= {title}\n\nContent.\n",
        "tableSources": [],
        "metadata": {
            "title": title, "summary": "", "byline": "", "tags": [], "draft": True,
            "date": "2026-02-19", "publishAt": None, "visibility": "public", "sticky": False,
            "parentCategory": None, "parentSlug": None, "license": None, "cover": None,
        },
    }


def managed_post(server: Server, results: Results, session: str, name: str, category_slug: str,
                 index: int, deadline: float) -> dict:
    row = {"index": index, "started_s": results.elapsed(), "end": "unfinished"}
    if time.monotonic() >= deadline:
        return row | {"not_started": True}

    def call(method: str, path: str, body: object = None) -> Reply:
        left = deadline - time.monotonic()
        if left <= 0:
            return Reply("deadline", 0)
        return server.call(method, path, session, body, min(left, WRITE_TIMEOUT))

    create = call("POST", f"/api/spaces/{SPACE}/post-documents", {
        "requestId": str(uuid.uuid4()), "draftSessionId": str(uuid.uuid4()), "category": category_slug,
        "kind": "automatic", "editSession": str(uuid.uuid4()), "document": article(f"{name} {index}"),
    })
    row.update(create_status=create.status, create_s=create.seconds)
    results.record("request", run=name, probe="managed_create", index=index,
                   status=create.status, took_s=create.seconds)
    if create.status != 200:
        return row | {"end": "not created" if time.monotonic() < deadline else "unfinished"}
    draft = create.json()
    post = draft["postId"]
    path = f"/api/post-documents/{post}"
    sent = time.monotonic()
    request_id = str(uuid.uuid4())
    publish = call("POST", f"{path}/publish", {"expectedRevision": draft["draftRevision"], "requestId": request_id})
    row.update(post_id=post, request_id=request_id, publish_status=publish.status, publish_s=publish.seconds)
    results.record("request", run=name, probe="managed_publish", index=index,
                   status=publish.status, took_s=publish.seconds)
    if publish.status not in (200, 202):
        return row | {"end": "not queued" if time.monotonic() < deadline else "unfinished"}
    operation = publish.json()
    updates_path = f"{path}/publications/{operation['id']}"
    while operation["status"] in PENDING and time.monotonic() < deadline:
        time.sleep(max(0, min(1, deadline - time.monotonic())))
        reply = call("GET", updates_path)
        if reply.status == 200:
            operation = reply.json()
    if operation["status"] in TERMINAL:
        row.update(end=operation["status"], to_end_s=round(time.monotonic() - sent, 3))
    return row


def record_managed(results: Results, name: str, row: dict, **fields: object) -> None:
    safe_row = {key: value for key, value in row.items() if key not in {"post_id", "request_id"}}
    results.record("request", run=name, **safe_row, **fields)


def summarize_managed(server: Server, site: Path, results: Results, name: str, rows: list[dict],
                      subset_size: int, started: float, counts: dict) -> None:
    with database(site) as db:
        for row in rows:
            stored = db.execute("SELECT 1 FROM post_published_sources WHERE post_id = ?", (row.get("post_id"),))
            operation = db.execute(
                "SELECT status FROM publication_operations WHERE resource_kind = 'post' AND request_id = ?",
                (row.get("request_id"),),
            ).fetchone()
            row.update(stored=stored.fetchone() is not None, end_db=operation[0] if operation else None)
            record_managed(results, name, row, probe="managed_verify")

    def summary(mine: list[dict]) -> dict:
        return {
            "count": len(mine),
            "publish_latency": latency([r["publish_s"] for r in mine if "publish_s" in r]),
            "terminal_latency": latency([r["to_end_s"] for r in mine if "to_end_s" in r]),
            "ends": dict(Counter(r["end"] for r in mine)),
            "durable_ends": dict(Counter(r["end_db"] or "no operation" for r in mine)),
            "terminal_disagreements": sum(r["end"] in TERMINAL and r["end"] != r["end_db"] for r in mine),
            "stored": sum(r["stored"] for r in mine),
            "counts": classify_outcomes([], mine),
        }

    results.record(
        "managed_finished", run=name, total_s=round(time.monotonic() - started, 3), full=summary(rows),
        matched_subset=summary([row for row in rows if row["index"] <= subset_size]),
        log_counts=changed_counts(counts, server.log_counts()),
    )


def managed_runs(server: Server, site: Path, results: Results, session: str) -> None:
    name = "Managed Serial"
    counts = server.log_counts()
    started = time.monotonic()
    deadline = started + MANAGED_LIMIT
    slug = category(server, session, name)
    results.record("managed_started", run=name, limit_s=MANAGED_LIMIT, parallel=1, initial_count=20)
    first = managed_post(server, results, session, name, slug, 1, deadline)
    record_managed(results, name, first, probe="managed_end")
    requested_subset = os.getenv("SAKKA_BENCH_MANAGED_SUBSET") == "1"
    shrunk = requested_subset or first.get("to_end_s", float("inf")) > SLOW_MANAGED
    serial_count, parallel_count = (5, 10) if shrunk else (20, 20)
    results.record("managed_size_selected", first_end=first["end"], first_to_end_s=first.get("to_end_s"),
                   serial=serial_count, concurrent=parallel_count, forced_subset=requested_subset)
    rows = [first]
    for index in range(2, serial_count + 1):
        row = managed_post(server, results, session, name, slug, index, deadline)
        rows.append(row)
        record_managed(results, name, row, probe="managed_end")
    summarize_managed(server, site, results, name, rows, 5, started, counts)

    time.sleep(5)
    name = "Managed Parallel"
    counts = server.log_counts()
    started = time.monotonic()
    deadline = started + MANAGED_LIMIT
    slug = category(server, session, name)
    results.record("managed_started", run=name, limit_s=MANAGED_LIMIT, parallel=parallel_count,
                   initial_count=parallel_count)
    with ThreadPoolExecutor(max_workers=parallel_count) as pool:
        futures = [pool.submit(managed_post, server, results, session, name, slug, index, deadline)
                   for index in range(1, parallel_count + 1)]
        rows = []
        for future in as_completed(futures):
            row = future.result()
            rows.append(row)
            record_managed(results, name, row, probe="managed_end")
    summarize_managed(server, site, results, name, rows, 10, started, counts)


def run(binary: Path, output: Path, seed: Path) -> None:
    binary, output, seed = [Path(os.path.abspath(path)) for path in (binary, output, seed)]
    for path in (output, seed):
        reject_symlinks(path)
    if output.exists():
        raise FileExistsError(output)
    if seed == output or seed in output.parents or output in seed.parents:
        raise ValueError("the run and seed directories must be separate")
    reject_symlinks(binary)
    if sys.platform != "linux" or not binary.is_file() or not os.access(binary, os.X_OK):
        raise ValueError("use an executable Sakka binary and run this driver under Linux")
    binary = binary.resolve(strict=True)
    output.mkdir()
    results = Results(output / "measurements.jsonl")
    results.record(
        "run_started", sha256=sha256_file(binary), revision=os.getenv("SAKKA_BENCH_REVISION", "unreported"),
        toolchain=os.getenv("SAKKA_BENCH_TOOLCHAIN", "unreported"),
        scheduler=os.getenv("SAKKA_BENCH_SCHEDULER", "unreported"),
        read_timeout_s=READ_TIMEOUT, write_timeout_s=WRITE_TIMEOUT,
    )
    manifest, fresh_seed = prepare_seed(seed)
    site = output / "site"
    shutil.copytree(seed / "site", site, symlinks=True)
    if source_manifest(site) != manifest["files"]:
        raise ValueError("the benchmark seed changed while it was being copied")
    source_digest = hashlib.sha256(json.dumps(manifest, sort_keys=True).encode()).hexdigest()
    with serve(binary, site, output, results) as server:
        verify_seed(server, site)
        results.record("seed_verified", posts=POST_COUNT, sha256=source_digest, created=fresh_seed)
        if fresh_seed:
            if source_manifest(seed / "site") != manifest["files"]:
                raise ValueError("the original seed changed before it could be sealed")
            with (seed / "manifest.json").open("x", encoding="utf-8") as seal:
                json.dump(manifest, seal, sort_keys=True)
        session = bootstrap(server, site)
        for name in ("plain", "writer", "holds"):
            sample_build(server, site, results, session, name)
            time.sleep(10)
        for name, width in (("Publish Serial", 1), ("Publish Parallel", 20)):
            legacy_run(server, site, results, session, name, width)
        managed_runs(server, site, results, session)
    results.record("run_finished")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("run_directory", type=Path)
    parser.add_argument("seed_directory", type=Path)
    args = parser.parse_args()
    run(args.binary, args.run_directory, args.seed_directory)
