"""Keep local validation in sync with the hosted workflow."""
from copy import deepcopy
import json
from pathlib import Path
import tempfile
import unittest
import yaml

from _ci_pipeline import CHECKS, local_pipeline, verify_results, assembly_step


class PipelineTests(unittest.TestCase):
    def setUp(self):
        self.config = yaml.safe_load((Path(__file__).parents[1] / '.woodpecker.yml').read_text())

    def test_exact_checks_and_original_commands(self):
        generated = local_pipeline(self.config)
        self.assertEqual(list(CHECKS), list(generated['steps']))
        previous = None
        for name, step in generated['steps'].items():
            original = assembly_step(self.config['steps']['publish-image']) if name == 'assemble-image' else self.config['steps'][name]
            self.assertEqual(original['image'], step['image'])
            self.assertEqual(original['commands'], step['commands'][:-1])
            self.assertEqual([previous] if previous else [], step['depends_on'])
            self.assertNotIn('when', step)
            previous = name

    def test_postgres_service_runs_whenever_its_step_does(self):
        service = self.config['services']['postgres']
        self.assertEqual(self.config['steps']['test-postgres']['when'], service['when'])
        self.assertIn('test-postgres', self.config['steps']['sign']['depends_on'])
        generated = local_pipeline(self.config)['services']['postgres']
        self.assertEqual(service['image'], generated['image'])
        self.assertEqual(service['entrypoint'], generated['entrypoint'])
        self.assertNotIn('when', generated)

    def test_assembly_keeps_builder_arguments_but_never_pushes_or_uses_secrets(self):
        step = assembly_step(self.config['steps']['publish-image'])
        command = step['commands'][0]
        self.assertIn('--no-push ', command)
        self.assertIn('--no-push-cache', command)
        self.assertIn('--build-arg TARGETARCH=amd64', command)
        self.assertIn('--build-arg MEDIA_TOOLS=true', command)
        self.assertIn('container.tar', command)
        self.assertNotIn('settings', step)
        self.assertNotIn('from_secret', repr(step))
        self.config['steps']['publish-image']['settings']['unsupported_setting'] = True
        with self.assertRaises(ValueError):
            assembly_step(self.config['steps']['publish-image'])

    def test_unknown_and_missing_checks_fail(self):
        for change in ('extra', 'missing'):
            config = deepcopy(self.config)
            if change == 'extra':
                config['steps']['new-check'] = {'image': 'alpine', 'commands': ['true']}
            else:
                del config['steps']['test-browser']
            with self.assertRaises(ValueError):
                local_pipeline(config)

    def test_secrets_in_validation_steps_are_refused(self):
        self.config['steps']['test-web']['environment'] = {'TOKEN': {'from_secret': 'token'}}
        with self.assertRaises(ValueError):
            local_pipeline(self.config)

    def test_secrets_in_services_are_refused(self):
        self.config['services']['postgres']['environment']['TOKEN'] = {'from_secret': 'token'}
        with self.assertRaises(ValueError):
            local_pipeline(self.config)

    def test_results_require_every_marker_and_nonempty_successful_browser_run(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            for name in CHECKS:
                (out / (name + '.ok')).write_text('complete\n')
            report = out / 'browser.json'
            report.write_text(json.dumps({'stats': {'expected': 10, 'unexpected': 0, 'flaky': 1, 'skipped': 0}}))
            self.assertEqual(10, verify_results(out)['expected'])
            for bad in ({'expected': 0, 'unexpected': 0, 'flaky': 0, 'skipped': 0},
                        {'expected': 10, 'unexpected': 1, 'flaky': 0, 'skipped': 0}, {}):
                report.write_text(json.dumps({'stats': bad}))
                with self.assertRaises(RuntimeError):
                    verify_results(out)
            report.write_text(json.dumps({'stats': {'expected': 10, 'unexpected': 0, 'flaky': 0, 'skipped': 0}}))
            (out / 'test-engine.ok').unlink()
            with self.assertRaises(RuntimeError):
                verify_results(out)


if __name__ == '__main__':
    unittest.main()
