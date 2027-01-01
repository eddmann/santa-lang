"""Regressions for the build selectors used in the reference walkthrough."""
import io
import os
import socket
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import engines
import registry
import scaling


class Selection(unittest.TestCase):
    def dry_run(self, *options):
        env = dict(os.environ, SANTA="/reference/dancer", MAKEFLAGS="")
        return subprocess.check_output(
            ["make", "-n", *options], cwd=engines.ROOT, env=env, text=True, stderr=subprocess.STDOUT
        )

    def test_desktop_registry(self):
        firmware = set()
        for name, entry in engines.ENGINES.items():
            with self.subTest(engine=name):
                folder = engines.ROOT / "implementations" / name
                for guide in ("README.md", "ARCHITECTURE.md"):
                    self.assertTrue((folder / guide).is_file())
                self.assertEqual(Path(entry["binary"]).name, "santa")
                self.assertIn("desktop", entry["targets"])
                self.assertIn(entry["growth"], ("required", "advisory"))
                self.assertTrue(entry["model"] and entry["host"])
                if "esp32s3" in entry["targets"]:
                    firmware.add(name)
                    self.assertTrue((folder / "firmware" / "Makefile").is_file())
        self.assertEqual(firmware, {"vixen"})

    def test_group_selection(self):
        self.assertEqual(registry.select("all"), list(engines.ENGINES))
        self.assertEqual(len(registry.select("standard")), 7)
        self.assertEqual(registry.select("standard"), engines.STANDARD)
        self.assertIn("engines.py build dancer", self.dry_run("build", "IMPL=dancer"))
        for name in ("interpreter", "compiler", "lean"):
            with self.assertRaises(ValueError):
                registry.select(name)

    def test_launcher_inventory_checks_the_build_behind_a_script(self):
        with tempfile.TemporaryDirectory() as tmp:
            env = dict(os.environ, SANTA_ENGINE_ROOT=tmp, SANTA="/unknown/host")
            launcher = engines.ROOT / "santa"

            def inventory():
                rows = subprocess.check_output([launcher, "--list"], cwd=tmp, env=env, text=True)
                return {row.split()[0]: row.split(" · ")[-1] for row in rows.splitlines()}

            folder = Path(tmp) / "implementations/prancer"
            (folder / "ebin").mkdir(parents=True)
            script = folder / "santa"
            script.touch(mode=0o755)
            rows = inventory()
            self.assertEqual(list(rows), [*engines.ENGINES, "interpreter", "compiler"])
            self.assertEqual(rows["prancer"], "unbuilt")
            self.assertEqual(rows["interpreter"], "needs a Santa host")
            self.assertEqual(rows["blitzen"], "unbuilt, preview")
            (folder / "ebin/santa_standard.beam").touch()
            self.assertEqual(inventory()["prancer"], "built")

    def test_preview_selection(self):
        self.assertEqual(set(engines.ENGINES) - set(engines.STANDARD), {"dasher", "blitzen"})
        self.assertEqual(scaling.STANDARD, engines.STANDARD)
        help_text = subprocess.check_output(["make", "-s", "help"], cwd=engines.ROOT, text=True)
        for name in engines.ENGINES:
            self.assertIn(name, help_text)

    def test_reference_host_does_not_override_registry(self):
        command = self.dry_run("conformance", "compare-core", "IMPL=all")
        for action in ("conformance", "compare-core"):
            self.assertIn(f"tooling/engines.py {action} all", command)
        self.assertNotIn("/reference/dancer", command)
        self.assertIn("/reference/dancer", self.dry_run("check-interpreter"))

    def test_explicit_external_adapter(self):
        command = self.dry_run("compare-core", "SANTA=/external/core")
        self.assertEqual(command.count("-- /external/core"), 2)
        self.assertNotIn("engines.py", command)

    def test_desktop_paths(self):
        for engine, path in (("comet", "santa"), ("vixen", "build/santa"),
                             ("dasher", "build/santa"), ("blitzen", "santa")):
            with self.subTest(engine=engine):
                registered = engines.ENGINES[engine]
                self.assertEqual(registered["name"], engine.title())
                self.assertEqual(registered["binary"], path)
                resolved = subprocess.check_output(
                    ["make", "-s", "cli-path", "IMPL=" + engine],
                    cwd=engines.ROOT, text=True, env=dict(os.environ, MAKEFLAGS=""),
                ).strip()
                self.assertEqual(Path(resolved), engines.ROOT / "implementations" / engine / path)

    def test_device_builds_are_separate(self):
        board = self.dry_run("firmware", "IMPL=vixen")
        emulator = self.dry_run("emulate", "IMPL=vixen", "OPTIONS=--suite runner")
        self.assertIn("build-board/", board)
        self.assertNotIn("build-qemu/", board)
        self.assertIn("build-qemu/", emulator)
        self.assertIn("--suite runner", emulator)
        self.assertNotIn("build-board/", emulator)
        with self.assertRaises(subprocess.CalledProcessError):
            self.dry_run("firmware", "IMPL=comet")

    def test_dasher_runtime_receipt(self):
        files = ("build/santa", "build/santa-core", "build/santa-transport",
                 "build/dasher.wasm", "build/standard.santa", "build/arguments.txt",
                 "host/main.cjs", "host/cli.cjs", "host/bridge.js")
        with tempfile.TemporaryDirectory() as tmp, patch.object(engines, "ROOT", Path(tmp)):
            folder = Path(tmp) / "implementations/dasher"
            for name in files:
                path = folder / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(name)
            binary = folder / engines.ENGINES["dasher"]["binary"]
            before = engines.payloads("dasher", binary)
            self.assertEqual(set(before), {"implementations/dasher/" + name for name in files})
            (folder / "build/dasher.wasm").write_bytes(b"new module")
            self.assertNotEqual(before, engines.payloads("dasher", binary))

    @patch.object(scaling, "TIMEOUT", 0)
    def test_scaling_timeout_stops_runtime_child(self):
        # Wait for a real child before starting the zero-second timeout. Only
        # killing the launcher would leave the child holding the socket open.
        script = """
import os
if os.fork():
    os.wait()
else:
    os.write(2, b"!")
    os.read(0, 1)
"""
        popen = subprocess.Popen
        host, child = socket.socketpair()
        with host, child:
            host.settimeout(5)

            def launch(cmd, **kwargs):
                proc = popen([sys.executable, "-c", script], stdin=child, stderr=child, **kwargs)
                child.close()
                self.assertEqual(host.recv(1), b"!")
                return proc

            with patch("scaling.subprocess.Popen", launch), self.assertRaises(subprocess.TimeoutExpired):
                scaling.cpu("santa", "42")
            self.assertEqual(host.recv(1), b"")

    @patch("sys.stdout", new_callable=io.StringIO)
    @patch.object(scaling, "cpu")
    def test_scaling_reports(self, cpu, output):
        for name in engines.ENGINES:
            with self.subTest(engine=name):
                advisory = name in {"comet", "vixen", "dasher", "blitzen"}
                report = io.StringIO()
                cpu.side_effect = [11, 1]
                failed = scaling.check(name, "^queue$", report=report)
                self.assertEqual(failed, [] if advisory else ["queue"])
                self.assertEqual("advisory" in report.getvalue(), advisory)
                self.assertIn("SLOW", report.getvalue())
                cpu.side_effect = subprocess.TimeoutExpired("santa", 60)
                self.assertEqual(scaling.check(name, "^queue$"), failed)
                self.assertEqual(scaling.check(name, "^queue$", strict=True), ["queue"])
                cpu.side_effect = subprocess.CalledProcessError(1, "santa")
                self.assertEqual(scaling.check(name, "^queue$"), ["queue"])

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
