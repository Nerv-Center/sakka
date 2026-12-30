"""Measure admin requests during cold builds on a disposable Linux site.

    python3 scripts/_bench_build_lock.py BINARY NEW_SCRATCH_DIRECTORY SEED_DIRECTORY
The driver seals and copies the synthetic seed, then writes measurements.jsonl.
Set SAKKA_BENCH_REVISION, SAKKA_BENCH_TOOLCHAIN and SAKKA_BENCH_SCHEDULER to
identify the binary. SAKKA_BENCH_BASELINE_RESULTS matches managed sizes and concurrency.
For smaller sizes, run the candidate with that variable unset, then rerun the
original with SAKKA_BENCH_BASELINE_RESULTS set to the candidate's measurements.jsonl.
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
from collections import Counter, deque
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
DRAIN_LIMIT = 120
HOLD_SPACING = 2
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
        "saved_after_timeout": sum(r["status"] in {408, 504, "timeout"} and r["stored"] is True for r in legacy),
        "saved_after_error": sum(r["status"] != 200 and r["stored"] is True for r in legacy),
        "reported_success_missing": sum(r["status"] == 200 and r["stored"] is False for r in legacy),
        "legacy_storage_disagreements": sum(
            r["stored"] is not None and r["exists_api"] in {200, 404} and (r["exists_api"] == 200) != r["stored"]
            for r in legacy
        ),
        "managed_reported_success_missing": sum(r["end"] == "succeeded" and r["stored"] is False for r in managed),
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
        if event not in {"request", "request_phase"}:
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
             timeout: float = READ_TIMEOUT, *, read_body: bool = True, deadline: float | None = None) -> Reply:
        started = time.monotonic()
        if deadline is not None:
            timeout = min(timeout, deadline - started)
            if timeout <= 0:
                return Reply("deadline", 0)
        connection = http.client.HTTPConnection("127.0.0.1", self.port, timeout=timeout)
        headers = {"Host": f"localhost:{self.port}", "Origin": f"http://localhost:{self.port}"}
        if session:
            headers["Cookie"] = session
        data = None
        if body is not None:
            headers["Content-Type"] = "application/json"
            data = json.dumps(body).encode()
        timer = None

        def interrupt(sock: socket.socket) -> None:
            try:
                sock.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass

        def response_time() -> float:
            return round(time.monotonic() - started, 3)

        try:
            if deadline is not None:
                connection.connect()
                timer = threading.Timer(max(0, deadline - time.monotonic()), interrupt, (connection.sock,))
                timer.start()
            connection.request(method, path, body=data, headers=headers)
            response = connection.getresponse()
            payload = response.read(2_000_001) if read_body else b""
            if deadline is not None and time.monotonic() >= deadline:
                return Reply("deadline", response_time())
            if len(payload) > 2_000_000:
                return Reply("response_too_large", response_time())
            cookie = next((value.split(";", 1)[0] for name, value in response.getheaders()
                           if name.lower() == "set-cookie" and value.startswith("sakka_session=")), "")
            return Reply(response.status, response_time(), payload, cookie)
        except TimeoutError:
            return Reply("timeout", response_time())
        except (OSError, http.client.HTTPException) as error:
            status = "deadline" if deadline is not None and time.monotonic() >= deadline else type(error).__name__
            return Reply(status, response_time())
        finally:
            if timer is not None:
                timer.cancel()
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
def serve(binary: Path, site: Path, output: Path, results: Results, workload: str):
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
        results.record("server_started", workload=workload)
        wait_for_server(process, server)
        results.record("server_ready", workload=workload, startup_s=round(time.monotonic() - start, 3))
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
        results.record("server_stopped", workload=workload, status=process.returncode, log_counts=server.log_counts())


@contextmanager
def database(site: Path, mode: str = "ro", timeout: float = 5):
    uri = f"{(site / 'sakka.sqlite').as_uri()}?mode={mode}"
    with closing(sqlite3.connect(uri, uri=True, timeout=timeout)) as db, db:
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


def provision_logouts(server: Server, results: Results, name: str, count: int) -> deque[str]:
    cookies = deque()
    attempts = 0
    for attempts in range(1, count + 1):
        try:
            cookies.append(server.login())
        except RuntimeError:
            break
        if attempts % 50 == 0:
            results.record("logout_provisioning", round=name, available=len(cookies), required=count)
    if len(set(cookies)) != len(cookies):
        raise RuntimeError("logout provisioning returned duplicate sessions")
    results.record("logout_provisioned", round=name, available=len(cookies), required=count,
                   failed_attempts=attempts - len(cookies))
    return cookies


def timed_probe(server: Server, results: Results, name: str, probe: str, method: str, path: str,
                cookie: str = "", *, timeout: float = READ_TIMEOUT) -> dict:
    begin = time.monotonic()
    started_s = results.elapsed()
    try:
        reply = server.call(method, path, cookie, timeout=timeout)
    except Exception as error:
        reply = Reply(f"worker_error:{type(error).__name__}", round(time.monotonic() - begin, 3))
    row = {"probe": probe, "status": reply.status, "took_s": reply.seconds, "started_s": started_s}
    results.record("request", round=name, **row)
    return row | {"sent_at": begin}


def cold_phase(sent_at: float, states: dict) -> str:
    if sent_at < states["requested_at"]:
        return "pre_build"
    if sent_at >= states.get("ended_at", float("inf")):
        return "post_build"
    if states.get("building_at", float("inf")) <= sent_at <= states.get("last_building_at", 0):
        return "building"
    return "unconfirmed"


def watch_build(server: Server, results: Results, session: str, name: str, states: dict,
                stop: threading.Event, deadline: float) -> None:
    states["requested_at"] = time.monotonic()
    reply = server.call("POST", "/api/build", session, timeout=WRITE_TIMEOUT, deadline=deadline)
    results.record("build_requested", round=name, status=reply.status, took_s=reply.seconds)
    build = reply.require("request build", 202).json()["id"]
    while not stop.is_set() and (sent := time.monotonic()) < deadline:
        reply = server.call("GET", f"/api/build/{build}", session, timeout=5, deadline=deadline)
        now = time.monotonic()
        state = reply.json()["status"] if reply.status == 200 else None
        if state == "building":
            states.setdefault("building_at", now)
            # The request started after any probe we can independently confirm overlapped.
            states["last_building_at"] = sent
        if state in TERMINAL:
            states.update(end=state, ended_at=now)
        results.record("request", round=name, probe="build_status", status=reply.status,
                       state=state, took_s=reply.seconds)
        if state in TERMINAL:
            return
        stop.wait(0.5)


def summarize_cold(results: Results, name: str, rows: list[dict], states: dict,
                   counts: dict, missed: int) -> bool:
    probe_names = list(PROBES) + ({"writer": ["writer_logout"], "holds": ["hold_logout"]}.get(name, []))
    groups = {phase: {probe: [] for probe in probe_names}
              for phase in ("pre_build", "building", "unconfirmed", "post_build")}
    for row in rows:
        sent = row["sent_at"]
        phase = cold_phase(sent, states)
        groups[phase][row["probe"]].append(row)
        results.record("request_phase", round=name, **{key: value for key, value in row.items() if key != "sent_at"},
                       phase=phase, build_offset_s=round(sent - states["building_at"], 3)
                       if "building_at" in states else None)
    overlapping = groups["building"]
    missing = [probe for probe in probe_names
               if not any(isinstance(row["status"], int) or row["status"] == "timeout"
                          for row in overlapping[probe])]
    observed = not missing and not missed and states.get("end") == "succeeded"
    results.record(
        "cold_round_finished", round=name, status=states.get("end", "unfinished"),
        build_s=round(states["ended_at"] - states["requested_at"], 3) if "ended_at" in states else None,
        observed_building_s=round(max(0, states["last_building_at"] - states["building_at"]), 3)
        if "building_at" in states else None,
        probes={phase: {probe: latency([row["took_s"] for row in samples]) | {
            "statuses": dict(Counter(str(row["status"]) for row in samples)),
        } for probe, samples in by_probe.items()} for phase, by_probe in groups.items()},
        missed_logout_attempts=missed, missing_overlapping_probes=missing,
        measurement="observed" if observed else "insufficient",
        log_counts=counts,
    )
    return observed


def sample_build(server: Server, site: Path, results: Results, session: str, name: str) -> bool:
    required = {"writer": 1, "holds": ROUND_LIMIT // HOLD_SPACING}.get(name, 0)
    cookies = provision_logouts(server, results, name, required) if required else deque()
    reset_caches(site)
    counts = server.log_counts()
    started = time.monotonic()
    deadline = started + ROUND_LIMIT
    states = {}
    stop = threading.Event()
    results.record("cold_round_started", round=name)
    pending = []
    missed = 0
    dispatched_logouts = 0

    with ThreadPoolExecutor(max_workers=len(PROBES) * (READ_TIMEOUT + 2) + 1) as reads, \
            ThreadPoolExecutor(max_workers=WRITE_TIMEOUT + 2) as logouts:
        tick_at = started
        logout_at = float("inf")
        watcher = None
        while (now := time.monotonic()) < deadline:
            if watcher and watcher.done():
                watcher.result()
            observed = states.copy()
            if now >= observed.get("ended_at", float("inf")) + 20:
                break
            if now >= tick_at:
                for probe, (path, auth) in PROBES.items():
                    pending.append(reads.submit(timed_probe, server, results, name, probe, "GET", path,
                                                session if auth else ""))
                tick_at += 1
            if watcher is None and now >= started + 5:
                watcher = reads.submit(watch_build, server, results, session, name, states, stop, deadline)
            if required and "building_at" in observed and "ended_at" not in observed:
                if logout_at == float("inf"):
                    logout_at = observed["building_at"] + (5 if name == "writer" else 0)
                if now >= logout_at:
                    probe = "writer_logout" if name == "writer" else "hold_logout"
                    if cookies:
                        pending.append(logouts.submit(timed_probe, server, results, name, probe, "POST",
                                                      "/api/auth/logout", cookies.popleft(), timeout=WRITE_TIMEOUT))
                        dispatched_logouts += 1
                    else:
                        missed += 1
                    logout_at += HOLD_SPACING
                    if name == "writer":
                        required = 0
            time.sleep(0.05)
        stop.set()
        if watcher:
            watcher.result()
    states.setdefault("requested_at", time.monotonic())
    if name != "plain" and not dispatched_logouts and not missed:
        missed = 1
    observed = summarize_cold(results, name, [future.result() for future in pending], states,
                              changed_counts(counts, server.log_counts()), missed)
    if states.get("end") != "succeeded":
        raise RuntimeError(f"cold build {name} did not succeed")
    return observed


def category(server: Server, session: str, name: str, deadline: float | None = None) -> str:
    reply = server.call("POST", f"/api/spaces/{SPACE}/categories", session, {"name": name},
                        WRITE_TIMEOUT, deadline=deadline)
    return reply.require("create fixture category", 200).json()["slug"]


def settle(rows: list[dict], observe, *, limit: float = DRAIN_LIMIT) -> bool:
    deadline = time.monotonic() + limit
    pending = rows
    while pending:
        for row in pending:
            try:
                row["durable"] = observe(row)
            except sqlite3.OperationalError as error:
                if getattr(error, "sqlite_errorcode", None) not in {sqlite3.SQLITE_BUSY, sqlite3.SQLITE_LOCKED}:
                    raise
                row["durable"] = "unknown"
        pending = [row for row in pending if row["durable"] == "unknown"]
        left = deadline - time.monotonic()
        if not pending or left <= 0:
            break
        time.sleep(min(1, left))
    return not pending


def rejected(status: int | str | None) -> bool:
    return isinstance(status, int) and 400 <= status < 500 and status != 408


def nonempty_file(path: Path) -> bool:
    try:
        info = path.stat()
    except FileNotFoundError:
        return False
    return stat.S_ISREG(info.st_mode) and info.st_size > 0


def read_publication_pointer(pointer: Path) -> bytes:
    if pointer.parent.resolve(strict=True) != pointer.parent or not stat.S_ISREG(pointer.lstat().st_mode):
        raise OSError("Public output manifest must be a regular file in the publication directory")
    flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_NONBLOCK", 0) | getattr(os, "O_BINARY", 0)
    with os.fdopen(os.open(pointer, flags), "rb", buffering=0) as manifest:
        if not stat.S_ISREG(os.fstat(manifest.fileno()).st_mode):
            raise OSError("Public output manifest must be a regular file")
        data = manifest.read(4097)
    if len(data) > 4096:
        raise ValueError("Public output manifest is too large")
    return data


def wait_for_publication(site: Path, category: str, expected: set[str], deadline: float) -> bool:
    generations = site.resolve() / "public" / ".sakka-public" / "generations"
    pointer = generations.parent / "current.json"
    sources = site / "content" / SPACE / category

    def complete() -> bool:
        before = read_publication_pointer(pointer)
        manifest = json.loads(before)
        if not isinstance(manifest, dict) or manifest.get("version") != 1:
            return False
        active = manifest.get("current")
        if not isinstance(active, str) or len(active) != 32 or set(active) - set("0123456789abcdef"):
            return False
        generation = generations / active
        if generation.is_symlink() or generation.resolve(strict=True) != generation:
            return False
        for slug in expected:
            page = generation / "blogs" / SPACE / category / slug / "index.html"
            if page.resolve(strict=True) != page or not nonempty_file(page) or not nonempty_file(sources / f"{slug}.typ"):
                return False
        with database(site, timeout=max(0, min(0.1, deadline - time.monotonic()))) as db:
            indexed = {slug for (slug,) in db.execute(
                "SELECT slug FROM public_build_state LEFT JOIN posts "
                "ON space = ? AND category = ? AND draft = 0 AND visibility = 'public' "
                "WHERE public_build_state.id = 1 AND published_revision >= privacy_revision",
                (SPACE, category),
            )}
        return bool(indexed) and expected <= indexed and read_publication_pointer(pointer) == before

    while time.monotonic() < deadline:
        try:
            if complete() and time.monotonic() <= deadline:
                return True
        except FileNotFoundError:
            pass  # The pointer or an old generation may disappear during activation.
        except sqlite3.OperationalError as error:
            code = getattr(error, "sqlite_errorcode", 0) & 0xFF
            if code not in {sqlite3.SQLITE_BUSY, sqlite3.SQLITE_LOCKED}:
                raise
        left = deadline - time.monotonic()
        if left > 0:
            time.sleep(min(1, left))
    return False


def legacy_run(server: Server, site: Path, results: Results, session: str, name: str, width: int) -> bool:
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
        responded = time.monotonic()
        row = {"index": index, "status": reply.status, "took_s": reply.seconds, "started_s": start}
        results.record("request", run=name, probe="legacy_publish", **row)
        return row | {"slug": slug, "responded": responded}

    with ThreadPoolExecutor(max_workers=width) as pool:
        rows = list(pool.map(post, range(1, 121)))
    final_response = max(row.pop("responded") for row in rows)
    deadline = final_response + DRAIN_LIMIT
    published = wait_for_publication(site, slug_prefix, {row["slug"] for row in rows}, deadline)
    observed_s = time.monotonic() - final_response

    def observe(row: dict) -> str:
        slug = row["slug"]
        exists_file = nonempty_file(site / "content" / SPACE / slug_prefix / f"{slug}.typ")
        row.update(exists_file=exists_file, stored=None)
        with database(site, timeout=0.1) as db:
            stored = db.execute(
                "SELECT 1 FROM posts WHERE space = ? AND category = ? AND slug = ? "
                "AND draft = 0 AND visibility = 'public'", (SPACE, slug_prefix, slug),
            ).fetchone()
        row["stored"] = bool(stored)
        if stored and exists_file:
            return "stored"
        return "rejected" if rejected(row["status"]) and not (stored or exists_file) else "unknown"

    settled = settle(rows, observe, limit=max(0, deadline - time.monotonic()))
    drained = settled and published

    def verify(row: dict) -> dict:
        api = server.call("GET", f"{url}/{row['slug']}", session, read_body=False)
        return row | {"exists_api": api.status}

    with ThreadPoolExecutor(max_workers=20) as pool:
        rows = list(pool.map(verify, rows))
    for row in rows:
        results.record("request", run=name, probe="legacy_verify", **row)
    results.record(
        "legacy_finished", run=name, publish_s=round(final_response - started, 3),
        publication_s=round(observed_s, 3) if published else None, observation_s=round(observed_s, 3),
        latency=latency([r["took_s"] for r in rows]),
        statuses=dict(Counter(str(r["status"]) for r in rows)), stored=sum(r["stored"] is True for r in rows),
        storage_unavailable=sum(r["stored"] is None for r in rows),
        file_storage_disagreements=sum(r["stored"] is not None and r["stored"] != r["exists_file"] for r in rows),
        counts=classify_outcomes(rows, []), durable=dict(Counter(r["durable"] for r in rows)),
        drain="settled" if drained else "inconclusive",
        log_counts=changed_counts(counts, server.log_counts()),
    )
    return drained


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
        return server.call(method, path, session, body, WRITE_TIMEOUT, deadline=deadline)

    row["create_request_id"] = str(uuid.uuid4())
    create = call("POST", f"/api/spaces/{SPACE}/post-documents", {
        "requestId": row["create_request_id"], "draftSessionId": str(uuid.uuid4()), "category": category_slug,
        "kind": "automatic", "editSession": str(uuid.uuid4()), "document": article(f"{name} {index}"),
    })
    row.update(create_status=create.status, create_s=create.seconds)
    results.record("request", run=name, probe="managed_create", index=index,
                   status=create.status, took_s=create.seconds)
    if create.status != 200 or time.monotonic() >= deadline:
        return row
    draft = create.json()
    post = draft["postId"]
    path = f"/api/post-documents/{post}"
    sent = time.monotonic()
    if sent >= deadline:
        return row | {"post_id": post}
    row.update(post_id=post, publish_request_id=str(uuid.uuid4()))
    publish = call("POST", f"{path}/publish",
                   {"expectedRevision": draft["draftRevision"], "requestId": row["publish_request_id"]})
    row.update(publish_status=publish.status, publish_s=publish.seconds)
    results.record("request", run=name, probe="managed_publish", index=index,
                   status=publish.status, took_s=publish.seconds)
    if publish.status not in (200, 202):
        return row
    operation = publish.json()
    updates_path = f"{path}/publications/{operation['id']}"
    while operation["status"] in PENDING and time.monotonic() < deadline:
        time.sleep(max(0, min(1, deadline - time.monotonic())))
        reply = call("GET", updates_path)
        if reply.status == 200:
            operation = reply.json()
    finished = time.monotonic()
    if operation["status"] in TERMINAL and finished < deadline:
        row.update(end=operation["status"], to_end_s=round(finished - sent, 3))
    return row


def record_managed(results: Results, name: str, row: dict, **fields: object) -> None:
    safe_row = {key: value for key, value in row.items()
                if key not in {"post_id", "create_request_id", "publish_request_id"}}
    results.record("request", run=name, **safe_row, **fields)


def observe_managed(site: Path, row: dict) -> str:
    row.update(stored=None, end_db=None)
    if row.get("not_started"):
        row["stored"] = False
        return "not_started"
    with database(site, timeout=0.1) as db:
        receipt = db.execute(
            "SELECT post_id FROM post_document_creation_receipts WHERE space = ? AND request_id = ?",
            (SPACE, row["create_request_id"]),
        ).fetchone()
        stored = db.execute(
            "SELECT 1 FROM post_published_sources WHERE post_id = ?", (receipt[0] if receipt else None,),
        ).fetchone()
        operation = db.execute(
            "SELECT status FROM publication_operations WHERE resource_kind = 'post' AND request_id = ?",
            (row.get("publish_request_id"),),
        ).fetchone()
    state = operation[0] if operation else None
    row.update(stored=bool(stored), end_db=state)
    if state in TERMINAL:
        return state
    if operation:
        return "unknown"
    if "publish_request_id" in row:
        return "rejected" if rejected(row["publish_status"]) else "unknown"
    if receipt:
        return "draft_only"
    return "rejected" if rejected(row["create_status"]) else "unknown"


def managed_plan(first: dict, inherited: tuple[int, int] | None) -> tuple[int, int]:
    if inherited is not None:
        return inherited
    return (5, 10) if first.get("to_end_s", float("inf")) > SLOW_MANAGED else (20, 20)


def read_baseline(path: str | None) -> tuple[tuple[int, int] | None, dict]:
    if not path:
        return None, {}
    plan = None
    stages = {}
    with Path(path).open(encoding="utf-8") as source:
        for line in source:
            row = json.loads(line)
            if row["event"] == "managed_size_selected":
                plan = (row["serial"], row["concurrent"])
            if row["event"] == "managed_finished":
                stages[row["run"]] = row["full"]
    if plan not in {(5, 10), (20, 20)}:
        raise ValueError("the baseline has no recognized managed run sizes")
    return plan, stages


def managed_comparison(candidate: dict, baseline: dict | None) -> str:
    if baseline is None:
        return "baseline_unavailable"
    if any(candidate[key] != baseline[key] for key in ("count", "parallel")):
        return "inconclusive"
    for run in (baseline, candidate):
        if run["completed_in_window"] != run["count"] or run["attempted"] != run["count"]:
            return "inconclusive"
    return "matched"


def summarize_managed(server: Server, results: Results, name: str, rows: list[dict],
                      width: int, started: float, counts: dict, baseline: dict | None) -> bool:
    for row in rows:
        record_managed(results, name, row, probe="managed_verify")
    summary = {
        "count": len(rows),
        "parallel": width,
        "attempted": sum(not r.get("not_started") for r in rows),
        "publish_attempted": sum("publish_request_id" in r for r in rows),
        "completed_in_window": sum(r["end"] in TERMINAL and r["end"] == r["end_db"] for r in rows),
        "succeeded_in_window": sum(r["end"] == r["end_db"] == "succeeded" for r in rows),
        "publish_latency": latency([r["publish_s"] for r in rows if "publish_s" in r]),
        "terminal_latency": latency([r["to_end_s"] for r in rows if "to_end_s" in r]),
        "ends": dict(Counter(r["end"] for r in rows)),
        "durable_ends": dict(Counter(r["durable"] for r in rows)),
        "stored": sum(r["stored"] is True for r in rows),
        "storage_unavailable": sum(r["stored"] is None for r in rows),
        "counts": classify_outcomes([], rows),
    }

    unknown = any(row["durable"] == "unknown" for row in rows)
    results.record(
        "managed_finished", run=name, total_s=round(time.monotonic() - started, 3), full=summary,
        comparison=managed_comparison(summary, baseline), drain="inconclusive" if unknown else "settled",
        log_counts=changed_counts(counts, server.log_counts()),
    )
    return not unknown


def managed_serial(server: Server, site: Path, results: Results, session: str,
                   inherited: tuple[int, int] | None, baseline: dict) -> tuple[int, bool]:
    name = "Managed Serial"
    counts = server.log_counts()
    started = time.monotonic()
    deadline = started + MANAGED_LIMIT
    slug = category(server, session, name, deadline)
    results.record("managed_started", run=name, limit_s=MANAGED_LIMIT, parallel=1)
    first = managed_post(server, results, session, name, slug, 1, deadline)
    record_managed(results, name, first, probe="managed_end")
    serial_count, parallel_count = managed_plan(first, inherited)
    results.record("managed_size_selected", first_end=first["end"], first_to_end_s=first.get("to_end_s"),
                   serial=serial_count, concurrent=parallel_count, inherited=inherited is not None)

    def reconcile(rows: list[dict], limit: float) -> bool:
        return settle(rows, lambda row: observe_managed(site, row), limit=limit)

    rows = [first]
    drained = reconcile(rows, max(0, deadline - time.monotonic()))
    for index in range(2, serial_count + 1):
        row = (managed_post(server, results, session, name, slug, index, deadline) if drained
               else {"index": index, "end": "unfinished", "not_started": True})
        rows.append(row)
        record_managed(results, name, row, probe="managed_end")
        drained = reconcile([row], max(0, deadline - time.monotonic())) and drained
    settled = summarize_managed(server, results, name, rows, 1, started, counts, baseline.get(name))
    return parallel_count, settled


def managed_parallel(server: Server, site: Path, results: Results, session: str,
                     parallel_count: int, baseline: dict) -> bool:
    name = "Managed Parallel"
    counts = server.log_counts()
    started = time.monotonic()
    deadline = started + MANAGED_LIMIT
    slug = category(server, session, name, deadline)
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
    settle(rows, lambda row: observe_managed(site, row), limit=max(0, deadline - time.monotonic()))
    return summarize_managed(server, results, name, rows, parallel_count, started, counts, baseline.get(name))


@contextmanager
def fixture(binary: Path, output: Path, seed: Path, results: Results, manifest: dict, workload: str):
    site = output / "site"
    shutil.copytree(seed / "site", site, symlinks=True)
    if source_manifest(site) != manifest["files"]:
        raise ValueError("the benchmark seed changed while it was being copied")
    with serve(binary, site, output, results, workload) as server:
        verify_seed(server, site)
        yield site, server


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
    inherited, baseline = read_baseline(os.getenv("SAKKA_BENCH_BASELINE_RESULTS"))
    output.mkdir()
    results = Results(output / "measurements.jsonl")
    results.record(
        "run_started", sha256=sha256_file(binary), revision=os.getenv("SAKKA_BENCH_REVISION", "unreported"),
        toolchain=os.getenv("SAKKA_BENCH_TOOLCHAIN", "unreported"),
        scheduler=os.getenv("SAKKA_BENCH_SCHEDULER", "unreported"),
        read_timeout_s=READ_TIMEOUT, write_timeout_s=WRITE_TIMEOUT,
    )
    manifest, fresh_seed = prepare_seed(seed)
    source_digest = hashlib.sha256(json.dumps(manifest, sort_keys=True).encode()).hexdigest()
    inconclusive = []
    with fixture(binary, output, seed, results, manifest, "Cold Builds") as (site, server):
        results.record("seed_verified", posts=POST_COUNT, sha256=source_digest, created=fresh_seed)
        if fresh_seed:
            if source_manifest(seed / "site") != manifest["files"]:
                raise ValueError("the original seed changed before it could be sealed")
            with (seed / "manifest.json").open("x", encoding="utf-8") as seal:
                json.dump(manifest, seal, sort_keys=True)
        session = bootstrap(server, site)
        cold_observed = True
        for name in ("plain", "writer", "holds"):
            try:
                if not sample_build(server, site, results, session, name):
                    cold_observed = False
            except RuntimeError as error:
                results.record("cold_round_failed", round=name, error=str(error))
                cold_observed = False
                break
            time.sleep(10)
        if not cold_observed:
            inconclusive.append("Cold Builds")

    for folder, name, width in (("legacy-serial", "Publish Serial", 1), ("legacy-parallel", "Publish Parallel", 20)):
        stage = output / folder
        stage.mkdir()
        with fixture(binary, stage, seed, results, manifest, name) as (site, server):
            if not legacy_run(server, site, results, bootstrap(server, site), name, width):
                inconclusive.append(name)

    serial = output / "managed-serial"
    serial.mkdir()
    with fixture(binary, serial, seed, results, manifest, "Managed Serial") as (site, server):
        parallel_count, settled = managed_serial(server, site, results, bootstrap(server, site), inherited, baseline)
    if not settled:
        inconclusive.append("Managed Serial")

    parallel = output / "managed-parallel"
    parallel.mkdir()
    with fixture(binary, parallel, seed, results, manifest, "Managed Parallel") as (site, server):
        if not managed_parallel(server, site, results, bootstrap(server, site), parallel_count, baseline):
            inconclusive.append("Managed Parallel")
    results.record("run_finished", inconclusive_workloads=inconclusive)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("run_directory", type=Path)
    parser.add_argument("seed_directory", type=Path)
    args = parser.parse_args()
    run(args.binary, args.run_directory, args.seed_directory)
