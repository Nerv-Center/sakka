"""Check the step that waits for another workflow of the same pipeline."""
import http.client
import io
import unittest
import urllib.error

from _ci_workflow import POLL_INTERVAL, main, verdict

STEPS = ['test-engine-postgres', 'test-engine-postgres-bins']
ENVIRON = {'CI_SYSTEM_URL': 'https://ci.example.org/', 'CI_REPO_ID': '7', 'CI_PIPELINE_NUMBER': '42'}
URL = 'https://ci.example.org/api/repos/7/pipelines/42'


def pipeline(state='success', steps=None, name='postgres'):
    """A pipeline as Woodpecker's API sends it, with a main workflow and one named `name`."""
    children = [{'name': step, 'state': step_state}
                for step, step_state in (steps or {'clone': 'success', 'postgres': 'success',
                                                   **{step: 'success' for step in STEPS}}).items()]
    return {'number': 42, 'status': 'running', 'workflows': [
        {'name': 'main', 'state': 'running', 'children': [{'name': 'sign', 'state': 'pending'}]},
        {'name': name, 'state': state, 'children': children}]}


def http_error(code):
    return urllib.error.HTTPError(URL, code, 'error', {}, None)


class VerdictTests(unittest.TestCase):
    def test_a_workflow_that_has_not_finished_is_waited_for(self):
        for state in ('created', 'pending', 'running', 'blocked'):
            with self.subTest(state=state):
                self.assertEqual(('wait', f'workflow postgres is {state}'), verdict(pipeline(state), 'postgres', STEPS))

    def test_a_workflow_whose_named_steps_succeeded_passes(self):
        self.assertEqual('pass', verdict(pipeline(), 'postgres', STEPS)[0])

    def test_duplicates_and_failures_of_unrequired_steps_are_ignored(self):
        answer = pipeline()
        answer['workflows'][1]['children'].append({'name': 'clone', 'state': 'failure'})
        self.assertEqual(('pass', ''), verdict(answer, 'postgres', STEPS))

    def test_invalid_workflow_and_step_lists_fail(self):
        for value in (1, {}, 'steps'):
            with self.subTest(value=value):
                answer = pipeline()
                answer['workflows'][1]['children'] = value
                self.assertEqual(('fail', 'invalid workflow postgres: children must be a list'),
                                 verdict(answer, 'postgres', STEPS))
                self.assertEqual(('fail', 'invalid pipeline: workflows must be a list'),
                                 verdict({'workflows': value}, 'postgres', STEPS))

    def test_invalid_entries_fail_even_alongside_valid_results(self):
        for entry in (None, {}, {'name': [], 'state': 'success'}, {'name': ' ', 'state': 'success'},
                      {'name': 'postgres', 'state': []}, {'name': 'other', 'state': ''},
                      {'name': 'other'}, {'state': 'success'}):
            with self.subTest(entry=entry):
                answer = pipeline()
                answer['workflows'].append(entry)
                result, message = verdict(answer, 'postgres', STEPS)
                self.assertEqual('fail', result)
                self.assertIn('invalid workflow', message)
                answer = pipeline()
                answer['workflows'][1]['children'].append(entry)
                result, message = verdict(answer, 'postgres', STEPS)
                self.assertEqual('fail', result)
                self.assertIn('invalid step', message)

    def test_a_workflow_that_ended_otherwise_fails_with_its_state(self):
        for state in ('failure', 'killed', 'error', 'skipped', 'declined', 'canceled'):
            with self.subTest(state=state):
                self.assertEqual(('fail', f'workflow postgres ended with state {state}'),
                                 verdict(pipeline(state), 'postgres', STEPS))

    def test_a_named_step_that_did_not_succeed_fails(self):
        steps = {'test-engine-postgres': 'success', 'test-engine-postgres-bins': 'skipped'}
        self.assertEqual(('fail', 'step test-engine-postgres-bins of workflow postgres ended with state skipped'),
                         verdict(pipeline(steps=steps), 'postgres', STEPS))

    def test_a_named_step_the_workflow_lacks_fails(self):
        self.assertEqual(('fail', 'workflow postgres has no step test-engine-postgres-bins'),
                         verdict(pipeline(steps={'test-engine-postgres': 'success'}), 'postgres', STEPS))

    def test_a_pipeline_without_the_workflow_fails(self):
        for answer in (pipeline(name='other'), {'number': 42}, {'workflows': None}, [], None):
            with self.subTest(answer=answer):
                self.assertEqual(('fail', 'the pipeline has no workflow postgres'), verdict(answer, 'postgres', STEPS))

    def test_two_workflows_of_the_name_fail(self):
        answer = pipeline()
        answer['workflows'].append(dict(answer['workflows'][1]))
        self.assertEqual(('fail', 'the pipeline has 2 workflows named postgres'), verdict(answer, 'postgres', STEPS))


class WaitTests(unittest.TestCase):
    def run_main(self, answers, environ=ENVIRON, argv=('postgres', *STEPS)):
        """Exit code, the URLs read, the sleeps and the output, with `answers` as what each read returns or raises."""
        answers, urls, sleeps, out = list(answers), [], [], io.StringIO()

        def fetch(url):
            urls.append(url)
            answer = answers.pop(0)
            if isinstance(answer, BaseException):
                raise answer
            return answer
        code = main(list(argv), environ, fetch=fetch, sleep=sleeps.append, out=out)
        return code, urls, sleeps, out.getvalue()

    def test_duplicate_required_steps_fail_immediately_in_either_order(self):
        for first, last in (('failure', 'success'), ('success', 'failure'), ('success', 'success')):
            with self.subTest(first=first, last=last):
                answer = pipeline(steps={STEPS[0]: first, STEPS[1]: 'success'})
                children = answer['workflows'][1]['children']
                children.append({'name': STEPS[0], 'state': last})
                self.assertEqual((1, [URL], [], f'workflow postgres has duplicate step {STEPS[0]}\n'),
                                 self.run_main([answer]))

    def test_invalid_workflow_state_ends_the_wait(self):
        self.assertEqual((1, [URL], [], 'invalid workflow: expected a nonblank name and state\n'),
                         self.run_main([pipeline([])]))

    def test_it_reads_this_pipeline_until_the_workflow_passes(self):
        code, urls, sleeps, out = self.run_main([pipeline('pending'), pipeline('running'), pipeline('running'),
                                                 pipeline()])
        self.assertEqual(0, code)
        self.assertEqual([URL] * 4, urls)
        self.assertEqual([POLL_INTERVAL] * 3, sleeps)
        # Each change of state is printed once.
        self.assertEqual('workflow postgres is pending\nworkflow postgres is running\nworkflow postgres passed\n', out)

    def test_a_failed_workflow_ends_the_wait_with_exit_1(self):
        code, _, sleeps, out = self.run_main([pipeline('running'), pipeline('failure')])
        self.assertEqual((1, [POLL_INTERVAL]), (code, sleeps))
        self.assertTrue(out.endswith('workflow postgres ended with state failure\n'), out)

    def test_network_and_server_errors_are_retried(self):
        error = urllib.error.URLError(TimeoutError('timed out'))
        code, urls, sleeps, out = self.run_main([error, http_error(502), ValueError('not JSON'), pipeline()])
        self.assertEqual((0, 4, 3), (code, len(urls), len(sleeps)))
        self.assertIn(f'{URL} could not be read', out)
        self.assertIn('HTTP 502', out)

    def test_broken_answers_are_retried(self):
        # A connection that drops mid-answer raises http.client errors, which are not OSError.
        answers = [http.client.IncompleteRead(b'{"workflows": ['), http.client.BadStatusLine('garbage'), pipeline()]
        code, urls, sleeps, out = self.run_main(answers)
        self.assertEqual((0, 3, 2), (code, len(urls), len(sleeps)))
        self.assertIn('IncompleteRead', out)

    def test_rate_limits_and_request_timeouts_are_retried(self):
        code, urls, sleeps, out = self.run_main([http_error(429), http_error(408), pipeline()])
        self.assertEqual((0, 3, 2), (code, len(urls), len(sleeps)))
        self.assertIn('HTTP 429', out)

    def test_a_refused_request_fails_at_once(self):
        for status in (401, 403, 404):
            with self.subTest(status=status):
                code, urls, sleeps, out = self.run_main([http_error(status)])
                self.assertEqual((1, 1, []), (code, len(urls), sleeps))
                self.assertIn(f'Woodpecker refused {URL} with HTTP {status}', out)

    def test_without_the_pipeline_variables_nothing_is_read(self):
        for name in ENVIRON:
            with self.subTest(missing=name):
                environ = {key: value for key, value in ENVIRON.items() if key != name}
                code, urls, _, out = self.run_main([], environ=environ)
                self.assertEqual((1, []), (code, urls))
                self.assertIn(name, out)

    def test_ids_that_are_not_numbers_are_refused(self):
        code, urls, _, out = self.run_main([], environ={**ENVIRON, 'CI_PIPELINE_NUMBER': '42/../../users'})
        self.assertEqual((1, []), (code, urls))
        self.assertIn('CI_PIPELINE_NUMBER', out)

    def test_a_workflow_and_at_least_one_step_are_required(self):
        code, urls, _, out = self.run_main([], argv=('postgres',))
        self.assertEqual((2, []), (code, urls))
        self.assertIn('usage:', out)


if __name__ == '__main__':
    unittest.main()
