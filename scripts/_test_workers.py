"""Choose bounded Rust test concurrency from local CPUs or visible CI limits.

Only reads resource controls; it does not change quotas or bound Cargo builds.
The memory budget is conservative scheduling guidance, not an OOM guarantee.
A CPU share lets test steps that run side by side on one CI runner divide its
CPUs instead of each taking up to MAX_WORKERS.
"""
from __future__ import annotations

from collections.abc import Mapping
from fractions import Fraction
import math
import os
from pathlib import Path, PurePosixPath
import re

GIB = 1024 ** 3
MAX_WORKERS = 8
MEMORY_RESERVE = GIB
MEMORY_PER_WORKER = GIB


def _read(path: Path) -> str | None:
    try:
        return path.read_text(encoding="utf-8").strip()
    except FileNotFoundError:
        return None


def _nonnegative(value: str) -> int:
    number = int(value)
    if number < 0:
        raise ValueError("negative resource value")
    return number


def _mount_path(value: str) -> PurePosixPath:
    value = re.sub(r"\\([0-7]{3})", lambda match: chr(int(match[1], 8)), value)
    path = PurePosixPath(value)
    if not path.is_absolute() or ".." in path.parts:
        raise ValueError("invalid cgroup path")
    return path


def _hierarchies(root: Path) -> list[tuple[str, list[Path]]]:
    membership = _read(root / "proc/self/cgroup")
    mounts = _read(root / "proc/self/mountinfo")
    if membership is None or mounts is None:
        raise ValueError("cgroup metadata missing")
    groups: dict[str, PurePosixPath] = {}
    for line in membership.splitlines():
        _, controllers, member = line.split(":", 2)
        for controller in controllers.split(","):
            if controller in ("", "cpu", "memory"):
                groups[controller] = _mount_path(member)

    result: list[tuple[str, list[Path]]] = []
    for line in mounts.splitlines():
        before, separator, after = line.partition(" - ")
        fields, fs = before.split(), after.split()
        if not separator or len(fields) < 6 or len(fs) < 3:
            raise ValueError("invalid mount metadata")
        if fs[0] not in ("cgroup", "cgroup2"):
            continue
        mount_root, mount_path = _mount_path(fields[3]), _mount_path(fields[4])
        controllers = [""] if fs[0] == "cgroup2" else fs[2].split(",")
        for controller in controllers:
            member = groups.get(controller)
            if member is None or controller not in ("", "cpu", "memory"):
                continue
            # A private cgroup namespace can report membership relative to its
            # root while mountinfo still names the host-side mounted subtree.
            relative = member.relative_to(mount_root) if member.is_relative_to(mount_root) else member.relative_to("/")
            mount = root.joinpath(*mount_path.parts[1:])
            leaf = mount.joinpath(*relative.parts)
            if not leaf.is_dir():
                raise ValueError("process cgroup directory missing")
            paths = [leaf]
            while paths[-1] != mount:
                paths.append(paths[-1].parent)
            result.append((controller, paths))
    if not result:
        raise ValueError("no visible process cgroup hierarchy")
    if set(groups) - {controller for controller, _ in result}:
        raise ValueError("cgroup controller mount unavailable")
    return result


def _linux_limits(root: Path) -> tuple[list[int], list[int]]:
    cpu_limits: list[int] = []
    memory_limits: list[int] = []
    meminfo = _read(root / "proc/meminfo") or ""
    available = re.search(r"^MemAvailable:\s+(\d+)\s+kB$", meminfo, re.MULTILINE)
    if available:
        memory_limits.append(int(available[1]) * 1024)
    for controller, paths in _hierarchies(root):
        for path in paths:
            if controller in ("", "cpu"):
                quota = _read(path / ("cpu.max" if controller == "" else "cpu.cfs_quota_us"))
                if quota is not None:
                    if controller == "":
                        amount, period = quota.split()
                    else:
                        amount, period = quota, _read(path / "cpu.cfs_period_us")
                    if period is None or int(period) <= 0:
                        raise ValueError("invalid CPU period")
                    if amount != ("max" if controller == "" else "-1"):
                        if int(amount) <= 0:
                            raise ValueError("invalid CPU quota")
                        cpu_limits.append(max(1, int(amount) // int(period)))
            if controller in ("", "memory"):
                names = ("memory.max", "memory.high") if controller == "" else ("memory.limit_in_bytes",)
                for name in names:
                    limit = _read(path / name)
                    if limit is None or (controller == "" and limit == "max"):
                        continue
                    usage = _read(path / ("memory.current" if controller == "" else "memory.usage_in_bytes"))
                    if usage is None:
                        raise ValueError("memory usage missing for finite limit")
                    memory_limits.append(max(0, _nonnegative(limit) - _nonnegative(usage)))
    return cpu_limits, memory_limits


def _available_cpus() -> int:
    count = os.cpu_count() or 1
    try:
        count = min(count, len(os.sched_getaffinity(0)))
    except AttributeError:
        pass
    return max(1, count)


def parse_cpu_share(text: str) -> Fraction:
    """A fraction of the CPUs such as "7/24": above zero and at most one."""
    if not re.fullmatch(r"[0-9]+(/[0-9]+)?", text):
        raise ValueError(f"CPU share {text!r} must be a fraction such as 7/24")
    try:
        share = Fraction(text)
    except ZeroDivisionError:
        raise ValueError(f"CPU share {text!r} divides by zero") from None
    if not 0 < share <= 1:
        raise ValueError(f"CPU share {text!r} must be above 0 and at most 1")
    return share


def _shared(cpus: int, cpu_share: Fraction | None, kind: str) -> tuple[int, str]:
    """The CPUs a step may use for tests, and how they were counted."""
    if cpu_share is None:
        return cpus, f"{kind} CPUs {cpus}"
    return max(1, math.floor(cpus * cpu_share)), f"share {cpu_share} of {cpus} {kind} CPUs"


def select_test_workers(
    environ: Mapping[str, str] | None = None, *, root: Path = Path("/"), cpu_share: Fraction | None = None,
) -> tuple[int, str]:
    """Return the worker count and its diagnostic explanation.

    `cpu_share` limits the workers to that fraction of the CPUs, rounded down
    but at least one. An explicit RUST_TEST_THREADS overrides it.
    """
    env = os.environ if environ is None else environ
    override = env.get("RUST_TEST_THREADS")
    if override is not None:
        try:
            workers = int(override)
        except ValueError:
            raise ValueError("RUST_TEST_THREADS must be a positive integer") from None
        if workers <= 0:
            raise ValueError("RUST_TEST_THREADS must be a positive integer")
        return workers, "explicit RUST_TEST_THREADS override"

    try:
        cpus = _available_cpus()
    except OSError as error:
        return 1, f"CPU affinity unavailable ({error}); conservative fallback"
    if env.get("CI", "").strip().lower() in ("", "0", "false", "no", "off"):
        cpus, counted = _shared(cpus, cpu_share, "available")
        return min(MAX_WORKERS, cpus), f"local cap {MAX_WORKERS}, {counted}"
    try:
        cpu_limits, memory_limits = _linux_limits(root)
        if not memory_limits:
            raise ValueError("available memory unknown")
    except (OSError, ValueError) as error:
        return 1, f"CI limits unavailable ({error}); conservative fallback"
    cpus, counted = _shared(min([cpus, *cpu_limits]), cpu_share, "effective")
    memory = min(memory_limits)
    memory_workers = max(1, (memory - MEMORY_RESERVE) // MEMORY_PER_WORKER)
    workers = min(MAX_WORKERS, cpus, memory_workers)
    return workers, (
        f"CI cap {MAX_WORKERS}, {counted}, available memory {memory / GIB:.2f} GiB; "
        "memory budget: 1 GiB reserve and 1 GiB per worker"
    )
