"""Regressions for the build selectors used in the reference walkthrough."""
import os
import subprocess
import unittest
from pathlib import Path
from unittest.mock import patch

import engines


class Selection(unittest.TestCase):
    def dry_run(self, *options):
        env = dict(os.environ, SANTA="/reference/dancer", MAKEFLAGS="")
        return subprocess.check_output(
            ["make", "-n", *options], cwd=engines.ROOT, env=env, text=True
        )

    def test_reference_host_does_not_override_registry(self):
        command = self.dry_run("conformance", "compare-core", "IMPL=all")
        for action in ("conformance", "compare-core"):
            self.assertIn(f"tooling/engines.py {action} all", command)
        self.assertNotIn("/reference/dancer", command)
        self.assertIn("/reference/dancer", self.dry_run("check-prancer"))

    def test_explicit_external_adapter(self):
        command = self.dry_run("compare-core", "SANTA=/external/core")
        self.assertEqual(command.count("-- /external/core"), 2)
        self.assertNotIn("engines.py", command)

    @patch.dict(os.environ, CARGO_TARGET_DIR="/shared")
    @patch.object(engines, "run")
    def test_same_named_rust_binaries_are_isolated(self, run):
        for name in ("dancer", "rudolph"):
            folder = engines.ROOT / "implementations" / name
            engines.build(name, folder, True)
            self.assertEqual(run.call_count, 2)
            for call in run.call_args_list:
                self.assertEqual(call.args[-2:], ("--target-dir", folder / "target"))
                self.assertEqual(folder / engines.ENGINES[name]["binary"],
                                 folder / "target/release/santa")
            run.reset_mock()
