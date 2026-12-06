"""scripts/check-ci-time.sh fails a workflow that ran past its time budget."""
from __future__ import annotations

import os
from pathlib import Path
import subprocess
import time
import unittest

SCRIPT = Path(__file__).resolve().parent / 'check-ci-time.sh'


def run(**variables: str) -> subprocess.CompletedProcess:
    """The script's result with only PATH and the given variables set."""
    return subprocess.run(['sh', str(SCRIPT)], env={'PATH': os.environ['PATH'], **variables},
                          capture_output=True, text=True)


@unittest.skipUnless(os.name == 'posix', 'CI runs the check in a POSIX shell')
class TimeCheckTests(unittest.TestCase):
    def test_within_the_budget_passes_and_prints_the_time(self):
        result = run(CI_PIPELINE_STARTED=str(int(time.time()) - 100), TIME_BUDGET_MINUTES='2',
                     CI_PIPELINE_NUMBER='7', CI_WORKFLOW_NAME='main')
        self.assertEqual(0, result.returncode)
        self.assertRegex(result.stdout.strip(),
                         r'^Pipeline 7, workflow main: 1 min 4[01] s since the workflow started, budget 2 min\.$')

    def test_over_the_budget_fails(self):
        result = run(CI_PIPELINE_STARTED=str(int(time.time()) - 7200), TIME_BUDGET_MINUTES='25')
        self.assertEqual(1, result.returncode)
        self.assertIn('The workflow ran over its budget of 25 min.', result.stderr)

    def test_a_missing_or_garbled_start_time_fails(self):
        for started in (None, '', 'abc', '-5'):
            with self.subTest(started=started):
                variables = {'TIME_BUDGET_MINUTES': '25'}
                if started is not None:
                    variables['CI_PIPELINE_STARTED'] = started
                result = run(**variables)
                self.assertEqual(2, result.returncode)
                self.assertIn('CI_PIPELINE_STARTED is not a number of seconds', result.stderr)

    def test_a_garbled_budget_fails(self):
        for budget in ('', 'x', '2.5'):
            with self.subTest(budget=budget):
                result = run(CI_PIPELINE_STARTED=str(int(time.time())), TIME_BUDGET_MINUTES=budget)
                self.assertEqual(2, result.returncode)
                self.assertIn('TIME_BUDGET_MINUTES is not a whole number of minutes', result.stderr)


if __name__ == '__main__':
    unittest.main()
