"""Load-test discovery and metric parsing across valid and malformed JSON."""
from __future__ import annotations

import json
import subprocess
import unittest
from unittest import mock

import _loadtest as loadtest


class LoadTestParsingTests(unittest.TestCase):
    def test_discovery_skips_invalid_entries_and_uses_first_reader_url(self) -> None:
        body = json.dumps([None, 7, [], {}, {"url": 42}, {"url": ""},
                           {"url": "/blogs/example/first/"}, {"url": "/second/"}]).encode()
        with mock.patch.object(loadtest, "http_get", return_value=(200, body)):
            self.assertEqual(loadtest.discover_reader_url("http://localhost:4444"),
                             "http://localhost:4444/blogs/example/first/")

    def test_discovery_ignores_failed_or_invalid_search_indexes(self) -> None:
        for status, body in ((503, b"[]"), (200, b"not json"), (200, b"\xff"),
                             (200, b'{"url":"/wrong-root/"}'), (200, b"null"), (200, b"[]")):
            with self.subTest(status=status, body=body), \
                 mock.patch.object(loadtest, "http_get", return_value=(status, body)):
                self.assertIsNone(loadtest.discover_reader_url("http://localhost:4444"))

    def test_metrics_convert_seconds_and_keep_numeric_status_counts(self) -> None:
        result = loadtest.metrics({
            "summary": {"requestsPerSec": 125.5, "successRate": 0.98, "average": 0.012},
            "latencyPercentiles": {"p99": 0.075},
            "statusCodeDistribution": {"200": 49, "503": 1, "invalid": "unknown"},
        })
        self.assertEqual(result, loadtest.Metrics(125.5, 0.98, 12.0, 75.0, {"200": 49, "503": 1}))
        self.assertEqual(loadtest.fmt_status(result.status), "200:49 503:1")

    def test_metrics_accept_alternative_percentile_key_and_missing_fields(self) -> None:
        result = loadtest.metrics({"latencyPercentiles": {"p99.0": 0.125}})
        self.assertEqual(result, loadtest.Metrics(0.0, 0.0, 0.0, 125.0, {}))

    def test_metrics_ignore_malformed_nested_shapes(self) -> None:
        result = loadtest.metrics({"summary": [], "latencyPercentiles": "wrong",
                                   "statusCodeDistribution": None})
        self.assertEqual(result, loadtest.Metrics(0.0, 0.0, 0.0, 0.0, {}))
        result = loadtest.metrics({"summary": {"average": "wrong"},
                                   "latencyPercentiles": {"p99": None, "p99.0": 0.25}})
        self.assertEqual(result.p99_ms, 250.0)
        self.assertEqual(result.avg_ms, 0.0)

    def test_oha_only_accepts_a_json_object(self) -> None:
        valid = subprocess.CompletedProcess(["oha"], 0, '{"summary":{"requestsPerSec":7}}', "")
        with mock.patch.object(loadtest.subprocess, "run", return_value=valid):
            self.assertEqual(loadtest.run_oha(["http://localhost/"], 1, 1),
                             {"summary": {"requestsPerSec": 7}})
        for output in ("broken", "[]", "null", '"text"'):
            result = subprocess.CompletedProcess(["oha"], 0, output, "")
            with self.subTest(output=output), \
                 mock.patch.object(loadtest.subprocess, "run", return_value=result):
                self.assertIsNone(loadtest.run_oha(["http://localhost/"], 1, 1))

    def test_missing_or_timed_out_oha_is_a_failed_run(self) -> None:
        for error in (FileNotFoundError(), subprocess.TimeoutExpired("oha", 61)):
            with self.subTest(error=type(error).__name__), \
                 mock.patch.object(loadtest.subprocess, "run", side_effect=error):
                self.assertIsNone(loadtest.run_oha(["http://localhost/"], 1, 1))


if __name__ == "__main__":
    unittest.main()
