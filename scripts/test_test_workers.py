"""Regression tests for local and constrained CI test-worker selection."""
from __future__ import annotations

from fractions import Fraction
import os
from pathlib import Path
import tempfile
import unittest
from unittest import mock

from _test_workers import parse_cpu_share, select_test_workers

GIB = 1024 ** 3


class TestWorkerLimits(unittest.TestCase):
    def setUp(self) -> None:
        self.temporary = tempfile.TemporaryDirectory(prefix="sakka-worker-limits-")
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.write("/proc/meminfo", f"MemTotal: {64 * GIB // 1024} kB\nMemAvailable: {32 * GIB // 1024} kB\n")
        self.cpu = self.enterContext(mock.patch.object(os, "cpu_count", return_value=64))
        self.affinity = self.enterContext(mock.patch.object(os, "sched_getaffinity", return_value=set(range(16)), create=True))

    def write(self, path: str, text: str) -> None:
        target = self.root / path.lstrip("/")
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text, encoding="utf-8")

    def v2(self, member: str = "/jobs/test", mount_root: str = "/") -> None:
        self.write("/proc/self/cgroup", f"0::{member}\n")
        self.write("/proc/self/mountinfo", f"30 20 0:30 {mount_root} /sys/fs/cgroup rw - cgroup2 cgroup rw\n")
        self.write("/sys/fs/cgroup/cgroup.controllers", "cpu memory cpuset\n")
        self.write("/sys/fs/cgroup/jobs/cpu.max", "max 100000\n")
        self.write("/sys/fs/cgroup/jobs/test/cpu.max", "max 100000\n")
        self.write("/sys/fs/cgroup/jobs/test/memory.max", "max\n")
        self.write("/sys/fs/cgroup/jobs/test/memory.high", "max\n")

    def choose(self, env: dict[str, str] | None = None, cpu_share: Fraction | None = None) -> tuple[int, str]:
        return select_test_workers({"CI": "woodpecker"} if env is None else env, root=self.root, cpu_share=cpu_share)

    def test_local_defaults_to_eight(self) -> None:
        self.assertEqual(self.choose({})[0], 8)

    def test_local_respects_smaller_affinity(self) -> None:
        self.affinity.return_value = {2, 6, 10}
        self.assertEqual(self.choose({})[0], 3)

    def test_unreadable_affinity_defaults_to_one(self) -> None:
        self.v2()
        self.affinity.side_effect = OSError("denied")
        for env in ({}, {"CI": "woodpecker"}):
            with self.subTest(env=env):
                count, reason = self.choose(env)
                self.assertEqual(count, 1)
                self.assertIn("CPU affinity unavailable", reason)
                self.assertIn("denied", reason)

    def test_false_ci_values_stay_local(self) -> None:
        for value in ("", "0", "false", "FALSE", "no", "off"):
            with self.subTest(value=value):
                self.assertEqual(self.choose({"CI": value})[0], 8)

    def test_explicit_positive_override_is_preserved(self) -> None:
        count, reason = self.choose({"CI": "woodpecker", "RUST_TEST_THREADS": "16"})
        self.assertEqual(count, 16)
        self.assertIn("override", reason)

    def test_invalid_override_is_rejected(self) -> None:
        for value in ("", "0", "-1", "many", "1.5"):
            with self.subTest(value=value), self.assertRaises(ValueError):
                self.choose({"RUST_TEST_THREADS": value})

    def test_v2_fractional_quota_rounds_down(self) -> None:
        self.v2()
        self.write("/sys/fs/cgroup/jobs/test/cpu.max", "250000 100000\n")
        self.assertEqual(self.choose()[0], 2)

    def test_fractional_cpu_still_allows_one_worker(self) -> None:
        self.v2()
        self.write("/sys/fs/cgroup/jobs/test/cpu.max", "50000 100000\n")
        self.assertEqual(self.choose()[0], 1)

    def test_unlimited_leaf_cannot_escape_parent_cpu_limit(self) -> None:
        self.v2()
        self.write("/sys/fs/cgroup/jobs/cpu.max", "300000 100000\n")
        self.assertEqual(self.choose()[0], 3)

    def test_affinity_limits_unrestricted_cpu_quota(self) -> None:
        self.v2()
        self.affinity.return_value = {0, 4}
        self.assertEqual(self.choose()[0], 2)

    def test_unlimited_cgroup_is_still_capped_at_eight(self) -> None:
        self.v2()
        self.assertEqual(self.choose()[0], 8)

    def test_memory_limit_subtracts_usage_and_reserve(self) -> None:
        self.v2()
        self.write("/sys/fs/cgroup/jobs/test/memory.max", str(5 * GIB))
        self.write("/sys/fs/cgroup/jobs/test/memory.current", str(GIB))
        self.assertEqual(self.choose()[0], 3)

    def test_parent_memory_accounts_for_sibling_usage(self) -> None:
        self.v2()
        self.write("/sys/fs/cgroup/jobs/memory.max", str(6 * GIB))
        self.write("/sys/fs/cgroup/jobs/memory.current", str(3 * GIB))
        self.assertEqual(self.choose()[0], 2)

    def test_memory_high_is_respected(self) -> None:
        self.v2()
        self.write("/sys/fs/cgroup/jobs/test/memory.high", str(4 * GIB))
        self.write("/sys/fs/cgroup/jobs/test/memory.current", str(GIB))
        self.assertEqual(self.choose()[0], 2)

    def test_host_available_memory_caps_unlimited_cgroup(self) -> None:
        self.v2()
        self.write("/proc/meminfo", f"MemAvailable: {3 * GIB // 1024} kB\n")
        self.assertEqual(self.choose()[0], 2)

    def test_zero_memory_headroom_is_not_unknown(self) -> None:
        self.v2()
        self.write("/sys/fs/cgroup/jobs/test/memory.max", str(GIB))
        self.write("/sys/fs/cgroup/jobs/test/memory.current", str(2 * GIB))
        count, reason = self.choose()
        self.assertEqual(count, 1)
        self.assertNotIn("unavailable", reason)

    def test_namespaced_cgroup_mount_uses_visible_root(self) -> None:
        self.v2(member="/", mount_root="/docker/container")
        self.write("/sys/fs/cgroup/cpu.max", "200000 100000\n")
        self.assertEqual(self.choose()[0], 2)

    def test_subtree_mount_maps_full_membership(self) -> None:
        self.v2(member="/docker/container/jobs/test", mount_root="/docker/container")
        self.write("/sys/fs/cgroup/jobs/test/cpu.max", "300000 100000\n")
        self.assertEqual(self.choose()[0], 3)

    def test_mount_root_limits_are_included(self) -> None:
        self.v2()
        self.write("/sys/fs/cgroup/cpu.max", "200000 100000\n")
        self.assertEqual(self.choose()[0], 2)

    def test_v1_combined_cpu_controller_and_memory(self) -> None:
        self.write("/proc/self/cgroup", "5:cpu,cpuacct:/team/job\n6:memory:/team/job\n")
        self.write("/proc/self/mountinfo",
                   "30 20 0:30 / /sys/fs/cgroup/cpu,cpuacct rw - cgroup cgroup rw,cpu,cpuacct\n"
                   "31 20 0:31 / /sys/fs/cgroup/memory rw - cgroup cgroup rw,memory\n")
        self.write("/sys/fs/cgroup/cpu,cpuacct/team/job/cpu.cfs_quota_us", "-1")
        self.write("/sys/fs/cgroup/cpu,cpuacct/team/job/cpu.cfs_period_us", "100000")
        self.write("/sys/fs/cgroup/cpu,cpuacct/team/cpu.cfs_quota_us", "400000")
        self.write("/sys/fs/cgroup/cpu,cpuacct/team/cpu.cfs_period_us", "100000")
        self.write("/sys/fs/cgroup/memory/team/job/memory.limit_in_bytes", str(2 ** 63 - 4096))
        self.write("/sys/fs/cgroup/memory/team/job/memory.usage_in_bytes", "0")
        self.write("/sys/fs/cgroup/memory/team/memory.limit_in_bytes", str(5 * GIB))
        self.write("/sys/fs/cgroup/memory/team/memory.usage_in_bytes", str(2 * GIB))
        self.assertEqual(self.choose()[0], 2)

    def test_missing_discovery_falls_back_to_one_with_reason(self) -> None:
        count, reason = self.choose()
        self.assertEqual(count, 1)
        self.assertIn("unavailable", reason)

    def test_unknown_memory_falls_back_to_one(self) -> None:
        self.v2()
        (self.root / "proc/meminfo").unlink()
        self.assertEqual(self.choose()[0], 1)

    def test_finite_cgroup_memory_works_without_host_meminfo(self) -> None:
        self.v2()
        (self.root / "proc/meminfo").unlink()
        self.write("/sys/fs/cgroup/jobs/test/memory.max", str(5 * GIB))
        self.write("/sys/fs/cgroup/jobs/test/memory.current", str(GIB))
        self.assertEqual(self.choose()[0], 3)

    def test_malformed_controls_fail_conservatively(self) -> None:
        for value in ("garbage", "100000 0", "-5 100000", "max nope"):
            with self.subTest(value=value):
                self.v2()
                self.write("/sys/fs/cgroup/jobs/test/cpu.max", value)
                count, reason = self.choose()
                self.assertEqual(count, 1)
                self.assertIn("unavailable", reason)

    def test_finite_memory_without_usage_is_not_treated_as_free(self) -> None:
        self.v2()
        self.write("/sys/fs/cgroup/jobs/test/memory.max", str(16 * GIB))
        self.assertEqual(self.choose()[0], 1)

    def test_unreadable_control_fails_conservatively(self) -> None:
        self.v2()
        original = Path.read_text
        def read(path: Path, *args: object, **kwargs: object) -> str:
            if path.name == "cpu.max":
                raise PermissionError("denied")
            return original(path, encoding="utf-8")
        with mock.patch.object(Path, "read_text", read):
            count, reason = self.choose()
        self.assertEqual(count, 1)
        self.assertIn("unavailable", reason)

    def test_unmounted_v1_cpu_controller_falls_back_to_one(self) -> None:
        self.write("/proc/self/cgroup", "5:cpu,cpuacct:/team/job\n6:memory:/team/job\n")
        self.write("/proc/self/mountinfo",
                   "31 20 0:31 / /sys/fs/cgroup/memory rw - cgroup cgroup rw,memory\n")
        self.write("/sys/fs/cgroup/memory/team/job/memory.limit_in_bytes", str(32 * GIB))
        self.write("/sys/fs/cgroup/memory/team/job/memory.usage_in_bytes", "0")
        self.assertEqual(self.choose()[0], 1)

    def test_escaped_mount_path_is_decoded(self) -> None:
        self.write("/proc/self/cgroup", "0::/\n")
        self.write("/proc/self/mountinfo", "30 20 0:30 / /sys/fs/cgroup\\040space rw - cgroup2 cgroup rw\n")
        self.write("/sys/fs/cgroup space/cpu.max", "200000 100000")
        self.assertEqual(self.choose()[0], 2)

    def test_namespaced_nested_membership_is_mapped(self) -> None:
        self.v2(member="/jobs/test", mount_root="/docker/container")
        self.write("/sys/fs/cgroup/jobs/test/cpu.max", "300000 100000")
        self.assertEqual(self.choose()[0], 3)

    def test_malformed_memory_control_is_not_ignored(self) -> None:
        self.v2()
        self.write("/sys/fs/cgroup/jobs/test/memory.max", "broken")
        self.write("/sys/fs/cgroup/jobs/test/memory.current", "0")
        self.assertEqual(self.choose()[0], 1)

    def test_membership_cannot_escape_mount(self) -> None:
        self.v2(member="/../../outside")
        self.assertEqual(self.choose()[0], 1)

    def test_a_ci_share_takes_its_fraction_of_the_effective_cpus(self) -> None:
        self.v2()
        self.affinity.return_value = set(range(32))
        self.write("/sys/fs/cgroup/jobs/test/cpu.max", "2400000 100000\n")
        for share, workers in ((Fraction(7, 24), 7), (Fraction(4, 24), 4), (Fraction(1, 2), 8), (Fraction(1), 8)):
            with self.subTest(share=share):
                count, reason = self.choose(cpu_share=share)
                self.assertEqual(count, workers)
                self.assertIn(f"share {share} of 24 effective CPUs", reason)

    def test_a_share_rounds_down_but_keeps_one_worker(self) -> None:
        self.v2()
        for share, workers in ((Fraction(7, 24), 4), (Fraction(1, 24), 1)):
            with self.subTest(share=share):
                self.assertEqual(self.choose(cpu_share=share)[0], workers)

    def test_a_share_applies_to_local_runs(self) -> None:
        count, reason = self.choose({}, cpu_share=Fraction(1, 4))
        self.assertEqual(count, 4)
        self.assertIn("share 1/4 of 16 available CPUs", reason)

    def test_an_explicit_override_wins_over_a_share(self) -> None:
        # `just check release` runs one step at a time and sets RUST_TEST_THREADS.
        self.v2()
        self.assertEqual(self.choose({"CI": "woodpecker", "RUST_TEST_THREADS": "8"}, cpu_share=Fraction(1, 6))[0], 8)

    def test_a_share_is_a_fraction_above_zero_and_at_most_one(self) -> None:
        self.assertEqual(parse_cpu_share("7/24"), Fraction(7, 24))
        self.assertEqual(parse_cpu_share("1"), Fraction(1))
        for text in ("0", "0/24", "-1/24", "25/24", "1/0", "0.5", "half", ""):
            with self.subTest(text=text), self.assertRaises(ValueError):
                parse_cpu_share(text)


if __name__ == "__main__":
    unittest.main()
