#!/usr/bin/env python3
"""Capacity load test for a running sakka server, via `oha`.

    python scripts/_loadtest.py                     # all scenarios, :4444, 10s, c=50
    python scripts/_loadtest.py --duration 20 --connections 100
    python scripts/_loadtest.py --scenario dbapi    # one tier only

Drives oha against the public + API surfaces and prints a capacity table
(RPS, latency, status mix). Point it at a server you already started with
`just static` (production-like) or `just dev` — it does NOT start one.

The scenarios mirror the cost tiers of the request path:

    interstitial  GET a reader page WITHOUT the bot cookie -> cheap JS challenge
    realpage      GET a reader page WITH _sk=1 -> full themed HTML (gzipped)
    staticjson    GET /search-index.json -> static search data
    dbapi         GET /api/posts -> DB query + serialize
    preview       POST /api/preview -> Typst compile (dev_mode only; auth-free)

Reader-page URLs are discovered from /search-index.json, so this works
against any project's content, not just the dev blog. It is a smoke/capacity
guard, not a precision benchmark: the load generator shares the box with the
server, so the numbers are lower bounds — see the printed caveat.
"""
from __future__ import annotations

import argparse
import json
import shutil
import subprocess
import sys
import urllib.request
from typing import NamedTuple, TypeAlias

# The standard JSON decoder produces only these recursive value shapes.
JSONValue: TypeAlias = "dict[str, JSONValue] | list[JSONValue] | str | int | float | bool | None"

# A representative Typst document for the preview tier: heading, list, table,
# and math — enough to exercise a real compile rather than a trivial one.
PREVIEW_BODY = json.dumps(
    {
        "body": (
            "= Understanding Ownership\n\n"
            "The ownership system has three rules:\n\n"
            "+ Each value has an owner.\n"
            "+ Only one owner exists at a time.\n"
            "+ When the owner leaves scope, the value is dropped.\n\n"
            "#table(columns: 2, [*Concept*], [*Meaning*], "
            "[Move], [Transfer], [Borrow], [Reference])\n\n"
            "The theorem $a^2 + b^2 = c^2$ holds for right triangles.\n"
        )
    }
)

# The cookie a passed bot-challenge sets; sending it skips the interstitial.
PASS_COOKIE = "_sk=1"


class Scenario(NamedTuple):
    name: str
    label: str
    args: list[str]  # oha arguments after the shared -z / -c flags


class Metrics(NamedTuple):
    rps: float
    success: float  # 0..1
    avg_ms: float
    p99_ms: float
    status: dict[str, int]


def http_get(url: str, timeout: float = 5.0) -> tuple[int, bytes]:
    try:
        with urllib.request.urlopen(url, timeout=timeout) as r:
            return r.status, r.read()
    except Exception:
        return 0, b""


def server_up(base: str) -> bool:
    status, _ = http_get(f"{base}/api/settings", timeout=3)
    return status == 200


def discover_reader_url(base: str) -> str | None:
    """Pick a real reader-page URL from the search index, if the site has one."""
    status, body = http_get(f"{base}/search-index.json")
    if status != 200:
        return None
    try:
        idx: JSONValue = json.loads(body.decode())
    except (json.JSONDecodeError, UnicodeDecodeError):
        return None
    if isinstance(idx, list):
        for entry in idx:
            if isinstance(entry, dict):
                url = entry.get("url")
                if isinstance(url, str) and url:
                    return f"{base}{url}"
    return None


def build_scenarios(base: str, reader_url: str | None) -> list[Scenario]:
    scenarios: list[Scenario] = []
    if reader_url:
        scenarios.append(
            Scenario("interstitial", "bot challenge (no-JS flood)", [reader_url])
        )
        scenarios.append(
            Scenario(
                "realpage",
                "real themed page (_sk cookie)",
                ["-H", f"Cookie: {PASS_COOKIE}", reader_url],
            )
        )
    scenarios.append(
        Scenario("staticjson", "static /search-index.json", [f"{base}/search-index.json"])
    )
    scenarios.append(Scenario("dbapi", "DB /api/posts", [f"{base}/api/posts"]))
    scenarios.append(
        Scenario(
            "preview",
            "Typst preview (POST, dev_mode)",
            [
                "-m",
                "POST",
                "-d",
                PREVIEW_BODY,
                "-H",
                "Content-Type: application/json",
                f"{base}/api/preview",
            ],
        )
    )
    return scenarios


def run_oha(extra: list[str], duration: int, connections: int) -> dict[str, JSONValue] | None:
    """Run oha with JSON output; return the parsed result (or None on failure)."""
    cmd = [
        "oha",
        "--no-tui",
        "--output-format",
        "json",
        "-z",
        f"{duration}s",
        "-c",
        str(connections),
        *extra,
    ]
    try:
        out = subprocess.run(cmd, capture_output=True, text=True, timeout=duration + 60)
    except (FileNotFoundError, subprocess.TimeoutExpired):
        return None
    try:
        parsed: JSONValue = json.loads(out.stdout)
    except json.JSONDecodeError:
        return None
    return parsed if isinstance(parsed, dict) else None


def _num(d: dict[str, JSONValue], *keys: str) -> float:
    """First key present in d, coerced to float; 0.0 if none/non-numeric."""
    for k in keys:
        v = d.get(k)
        if isinstance(v, (int, float)):
            return float(v)
    return 0.0


def metrics(result: dict[str, JSONValue]) -> Metrics:
    """Pull the headline numbers out of oha's JSON, tolerant of key drift."""
    summary = result.get("summary")
    summary = summary if isinstance(summary, dict) else {}
    pcts = result.get("latencyPercentiles")
    pcts = pcts if isinstance(pcts, dict) else {}
    raw_status = result.get("statusCodeDistribution")
    raw_status = raw_status if isinstance(raw_status, dict) else {}
    status = {str(k): int(v) for k, v in raw_status.items() if isinstance(v, (int, float))}
    return Metrics(
        rps=_num(summary, "requestsPerSec"),
        success=_num(summary, "successRate"),
        avg_ms=_num(summary, "average") * 1000.0,  # oha emits seconds
        p99_ms=_num(pcts, "p99", "p99.0") * 1000.0,
        status=status,
    )


def fmt_status(status: dict[str, int]) -> str:
    if not status:
        return "-"
    return " ".join(f"{code}:{count}" for code, count in sorted(status.items()))


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Capacity load test (oha) for a running sakka server."
    )
    parser.add_argument("--port", default="4444", help="Server port (default 4444)")
    parser.add_argument("--host", default="127.0.0.1", help="Server host (default 127.0.0.1)")
    parser.add_argument("--duration", type=int, default=10, help="Seconds per scenario (default 10)")
    parser.add_argument(
        "--connections", type=int, default=50, help="Concurrent connections (default 50)"
    )
    parser.add_argument(
        "--scenario",
        default="all",
        help="all | interstitial | realpage | staticjson | dbapi | preview",
    )
    args = parser.parse_args()

    if shutil.which("oha") is None:
        print("ERROR: oha not found on PATH. Install it: cargo install oha (or scoop install oha).")
        return 1

    base = f"http://{args.host}:{args.port}"
    if not server_up(base):
        print(f"ERROR: no sakka server responding at {base}.")
        print("Start one first, e.g. `just static` (production-like) or `just dev`.")
        return 1

    reader_url = discover_reader_url(base)
    if reader_url is None:
        print("NOTE: no content in /search-index.json — skipping reader-page tiers.\n")
    scenarios = build_scenarios(base, reader_url)
    if args.scenario != "all":
        scenarios = [s for s in scenarios if s.name == args.scenario]
        if not scenarios:
            print(f"ERROR: unknown scenario '{args.scenario}'.")
            return 1

    print(f"Load test: {base}  |  {args.duration}s/scenario  |  c={args.connections}")
    print("Lower bounds: the load generator shares this box with the server.\n")
    header = f"{'scenario':<32} {'RPS':>10} {'avg ms':>8} {'p99 ms':>8} {'ok%':>6}  status"
    print(header)
    print("-" * len(header))

    failed = False
    for s in scenarios:
        result = run_oha(s.args, args.duration, args.connections)
        if result is None:
            print(f"{s.label:<32} {'(oha run failed)':>10}")
            failed = True
            continue
        m = metrics(result)
        print(
            f"{s.label:<32} {m.rps:>10,.0f} {m.avg_ms:>8.2f} "
            f"{m.p99_ms:>8.2f} {m.success * 100:>6.1f}  {fmt_status(m.status)}"
        )

    print("\nstatus codes: 200 served | 429 rate-limited (governor) | 503 preview cap shed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
