"""Run with python3 -B tests/test_measure_browser.py. No display or package needed."""
import importlib.util
import io
import json
import os
import subprocess
import sys
import unittest
from contextlib import ExitStack, redirect_stderr, redirect_stdout
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import Mock, call, patch


script = Path(__file__).resolve().parents[1] / "scripts/measure-browser.py"
spec = importlib.util.spec_from_file_location("measure_browser", script)
collector = importlib.util.module_from_spec(spec)
spec.loader.exec_module(collector)

DESKTOP = {(10, 1): ("QuireHut", 100, 1)}
ACTIVE = {**DESKTOP, (11, 2): ("QuireHut", 50, 10), (12, 3): ("WebKit", 10, 11),
          (13, 4): ("WebKit", 80, 10)}
TRIAL = {"os": "linux", "mode": "reader", "features": {
    "browser-reader": True, "browser-fixtures": False, "project-preview": False}}


class Measurements(unittest.TestCase):
    def setUp(self):
        self.output = io.StringIO()
        stack = ExitStack()
        self.addCleanup(stack.close)
        stack.enter_context(redirect_stdout(self.output))
        stack.enter_context(redirect_stderr(io.StringIO()))
        stack.enter_context(patch.object(collector, "sleep"))
        stack.enter_context(patch.object(collector, "x", return_value="12"))
        self.probe = stack.enter_context(patch.object(subprocess, "run", return_value=
            subprocess.CompletedProcess([], 0, json.dumps(TRIAL))))

    def rows(self):
        return [json.loads(line) for line in self.output.getvalue().splitlines()]

    def cli(self, *args):
        with (patch.object(sys, "argv", [str(script), sys.executable, "--after", "1", *args]),
              patch.dict(os.environ, DISPLAY=":1", WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=""),
              patch.object(collector.shutil, "which", return_value="xdotool"),
              patch.object(collector.ctypes, "CDLL") as libc):
            libc.return_value.prctl.return_value = 0
            collector.main()

    def test_existing_cli_measures_a_real_child_handshake_not_first_paint(self):
        python = subprocess.Popen

        def launch(command, **kwargs):
            self.assertEqual(command[1:], ["--offline-browser"])
            registry = Path(kwargs["env"]["QUIREHUT_BROWSER_HOME"]).parent / "features/registry"
            choices = json.loads(registry.read_bytes()[:512])
            self.assertEqual(choices["browser"], "ready")
            self.assertTrue(choices["version"].endswith("+browser-opt-in"))
            code = ("assert input() == 'quirehut-browser-v1'; print('ready', flush=True); "
                    "assert input() == 'prepare:1'; print('close:1:clear', flush=True); "
                    "assert input() == 'commit:1'; print('close:1:leaving', flush=True)")
            return python([sys.executable, "-c", code], **kwargs)

        def display(command, *args, **kwargs):
            return "WIDTH=560\nHEIGHT=400" if command == "getwindowgeometry" else "12"

        with patch.object(subprocess, "Popen", side_effect=launch), patch.object(collector, "x", side_effect=display) as x:
            self.cli("--settle", "2")
        x.assert_any_call("key", "ctrl+shift+a")
        config, controls, blank, switch, two, neighbour, resize, exit_row, closed = self.rows()
        self.assertIsNone(config["declared_build"])
        self.assertEqual(config["measured_build"], "local-trial")
        self.assertFalse(config["package_evidence"])
        self.assertEqual(config["browser_build_info"], TRIAL)
        self.assertEqual(self.probe.call_args.args[0][1:], ["--browser-build-info"])
        self.assertEqual(controls["controls_ready_ms"], controls["startup_ms"])
        self.assertIsNone(controls["first_paint_ms"])
        self.assertEqual(blank["scope"], "standalone-helper")
        self.assertEqual(len(blank["processes"]), 1)
        self.assertEqual([row["stage"] for row in (switch, two, neighbour, resize)],
                         ["switch", "two-blank-tabs", "return-to-neighbour", "new-tab-resize"])
        self.assertEqual([row["settle_seconds"] for row in (blank, two)], [2, 2])
        self.assertEqual(exit_row["stage"], "helper-exit")
        self.assertEqual(closed["remaining"], [])

    def test_a_slow_close_review_can_send_more_than_one_heartbeat(self):
        python = subprocess.Popen
        self.probe.return_value.stdout = json.dumps({**TRIAL, "mode": "live", "features": {
            **TRIAL["features"], "project-preview": True}})

        def launch(command, **kwargs):
            code = ("input(); print('ready', flush=True); input(); "
                    "print('close:1:asking\\nclose:1:asking\\nclose:1:clear', flush=True); "
                    "assert input() == 'commit:1'; print('close:1:leaving', flush=True)")
            return python([sys.executable, "-c", code], **kwargs)

        with patch.object(subprocess, "Popen", side_effect=launch), patch.object(collector, "project_check"):
            self.cli("--project")
        self.assertEqual(self.rows()[-1]["stage"], "closed")

    def test_exit_without_a_matching_commit_reply_is_not_a_clean_close(self):
        python = subprocess.Popen

        def launch(command, **kwargs):
            code = ("input(); print('ready', flush=True); input(); "
                    "print('close:1:clear', flush=True); input()")
            return python([sys.executable, "-c", code], **kwargs)

        with patch.object(subprocess, "Popen", side_effect=launch), patch.object(collector, "production_check"):
            with self.assertRaises(SystemExit) as failure:
                self.cli()
        self.assertEqual(failure.exception.code, 1)
        self.assertIn("confirm shutdown", str(failure.exception.__cause__))
        self.assertNotIn("helper-exit", [row["stage"] for row in self.rows()])

    def test_five_whole_app_states_include_only_the_helper_branch_in_its_subtotal(self):
        app = Mock(pid=10)
        app.poll.side_effect = lambda: 0 if app.wait.called else None
        app.wait.return_value = 0
        states = iter(["disabled", "ready", "ready", "ready", "disabled"])

        def operator():
            home = Path(launch.call_args.kwargs["env"]["HOME"])
            registry = home / ".config/studio.foliofern.desktop/features/registry"
            data = registry.read_bytes()
            choices = json.loads(data[:512])
            if self.rows()[-1]["stage"] == "desktop-window":
                self.assertEqual(choices["browser"], "disabled")
                self.assertTrue(data[512:])
            choices["browser"] = next(states)
            choices["version"] = "1.3.0" + ("+browser-opt-in" if choices["browser"] == "ready" else "")
            registry.write_bytes(json.dumps(choices).encode().ljust(512) + data[512:])

        opening = Path.open

        def open_file(path, *args, **kwargs):
            if path == Path("/proc/11/cmdline"):
                return io.BytesIO(b"QuireHut\0--offline-browser\0")
            if path == Path("/proc/13/cmdline"):
                return io.BytesIO(b"WebKit\0other\0--offline-browser\0")
            return opening(path, *args, **kwargs)

        later = {k: (name, ticks + k[0], parent) for k, (name, ticks, parent) in ACTIVE.items()}
        snapshots = [DESKTOP] * 8 + [ACTIVE, ACTIVE, later, later] + [DESKTOP] * 10 + [{}]
        writes = [0] * 4 + [0, 0, 0, 0, 1, 2, 4, None] + [0] * 4
        with (patch.object(subprocess, "Popen", return_value=app) as launch,
              patch.object(Path, "open", open_file), patch("builtins.input", operator),
              patch.object(collector, "tree", side_effect=snapshots), patch.object(collector, "pss", lambda pid: pid),
              patch.object(collector, "write_bytes", side_effect=writes),
              patch.object(os, "sysconf", return_value=100), patch.object(collector, "monotonic", side_effect=range(50))):
            self.cli("--whole-app", "--build", "debug", "--settle", "15")
        self.assertEqual(len(launch.call_args.args[0]), 1)
        app.terminate.assert_not_called()
        rows = self.rows()
        self.assertTrue(all(row["scope"] == "whole-app" for row in rows))
        self.assertEqual(rows[0]["declared_build"], "debug")
        self.assertEqual(rows[0]["measured_build"], "local-trial")
        self.assertFalse(rows[0]["package_evidence"])
        self.assertIsNone(rows[1]["controls_ready_ms"])
        self.assertIsNone(rows[1]["first_paint_ms"])
        self.assertEqual([row["stage"] for row in rows[2:]], [
            "never-enabled", "enabled-but-closed", "active", "helper-cleanup",
            "closed-again", "disabled-after-use", "closed"])
        active = rows[4]
        self.assertEqual(active["helper_pids"], [11, 12])
        self.assertEqual(active["helper_subtree"]["cpu_percent_one_core"], [23])
        self.assertEqual(active["helper_subtree"]["total_pss_kib"], 23)
        self.assertEqual(active["helper_subtree"]["write_bytes"], 6)
        self.assertIsNone(active["write_bytes"])
        self.assertEqual(active["total_pss_kib"], 46)
        self.assertEqual(active["pss_vs_enabled_closed_kib"], 36)
        self.assertEqual(rows[6]["pss_vs_enabled_closed_kib"], 0)
        self.assertEqual(collector.sleep.call_args_list.count(call(15)), 5)
        self.assertEqual(active["cpu_percent_one_core"], [46])
        for index in (2, 3, 6, 7):
            self.assertIsNone(rows[index]["helper_subtree"])
            self.assertEqual(rows[index]["cpu_percent_one_core"], [0])
        self.assertEqual(rows[5]["remaining"], [])
        self.assertEqual(rows[-1]["remaining"], [])

    def test_legacy_ready_does_not_prove_explicit_enablement(self):
        app = Mock(pid=10)
        app.poll.return_value = None

        def operator():
            if self.rows()[-1]["stage"] == "desktop-window":
                return
            registry = Path(launch.call_args.kwargs["env"]["HOME"]) / ".config/studio.foliofern.desktop/features/registry"
            data = registry.read_bytes()
            choices = json.loads(data[:512])
            choices["browser"] = "ready"
            registry.write_bytes(json.dumps(choices).encode().ljust(512) + data[512:])

        with (patch.object(subprocess, "Popen", return_value=app) as launch,
              patch("builtins.input", side_effect=operator),
              patch.object(collector, "tree", return_value=DESKTOP), patch.object(collector, "pss", return_value=1),
              self.assertRaises(SystemExit) as failure):
            self.cli("--whole-app")
        self.assertEqual(failure.exception.code, 1)
        self.assertIn("Expected Browser to be ready", self.rows()[-1]["reason"])
        self.assertNotIn("enabled-but-closed", [row["stage"] for row in self.rows()])

    def test_off_unknown_and_invalid_builds_fail_before_launch_or_prompts(self):
        off = {"os": "linux", "mode": "off", "features": {key: False for key in TRIAL["features"]}}
        for info in (off, {**TRIAL, "mode": "unknown"}, {**TRIAL, "os": "macos"}, {}, [],
                     {**TRIAL, "features": {}}, {**TRIAL, "features": {**TRIAL["features"], "browser-reader": "true"}},
                     {**TRIAL, "mode": "live"}):
            with self.subTest(info=info), patch("builtins.input") as prompt, patch.object(subprocess, "Popen") as launch:
                self.probe.return_value.stdout = json.dumps(info)
                with self.assertRaises(SystemExit):
                    self.cli("--whole-app")
                prompt.assert_not_called()
                launch.assert_not_called()

    def test_missing_failed_and_malformed_probe_fail_before_prompts(self):
        for error in (OSError("missing"), subprocess.TimeoutExpired([], 10),
                      subprocess.CalledProcessError(1, []), None):
            with self.subTest(error=error), patch("builtins.input") as prompt, patch.object(subprocess, "Popen") as launch:
                self.probe.side_effect = error
                self.probe.return_value.stdout = "legacy build output"
                with self.assertRaises(SystemExit):
                    self.cli("--whole-app")
                prompt.assert_not_called()
                launch.assert_not_called()

    def test_operator_package_claims_cannot_turn_trial_into_package_evidence(self):
        for build in ("release", "packaged"):
            with self.subTest(build=build), patch("builtins.input") as prompt, patch.object(subprocess, "Popen") as launch:
                with self.assertRaises(SystemExit):
                    self.cli("--whole-app", "--build", build)
                prompt.assert_not_called()
                launch.assert_not_called()

    def test_trial_modes_must_support_the_requested_workflow(self):
        for option in ("--project", "--draft", "--links", "--fixtures"):
            args = [option, "fixture.jsonl"] if option == "--links" else [option]
            with self.subTest(option=option), patch.object(subprocess, "Popen") as launch:
                with self.assertRaises(SystemExit):
                    self.cli(*args)
                launch.assert_not_called()

    def test_live_and_fixture_trials_are_measured_only_as_local_trials(self):
        for option in ("--project", "--draft", "--links", "--fixtures"):
            features = {**TRIAL["features"], "project-preview": True, "browser-fixtures": True}
            info = {**TRIAL, "mode": "live", "features": features}
            self.probe.return_value.stdout = json.dumps(info)
            args = [option, "fixture.jsonl"] if option == "--links" else [option]
            with self.subTest(option=option), patch.object(collector, "run") as run:
                self.cli(*args)
                run.assert_called_once()
                row = self.rows()[-1]
                self.assertEqual(row["browser_build_info"], info)
                self.assertEqual(row["measured_build"], "local-trial")
                self.assertFalse(row["package_evidence"])

    def test_unchanged_registry_cannot_be_reported_as_enabled(self):
        app = Mock(pid=10)
        app.poll.return_value = None
        with (patch.object(subprocess, "Popen", return_value=app), patch("builtins.input", return_value=""),
              patch.object(collector, "tree", return_value=DESKTOP), patch.object(collector, "pss", return_value=1),
              self.assertRaises(SystemExit) as failure):
            self.cli("--whole-app")
        self.assertEqual(failure.exception.code, 1)
        app.terminate.assert_called_once()
        self.assertEqual(self.rows()[-1]["stage"], "failed")
        self.assertIn("Expected Browser to be ready", self.rows()[-1]["reason"])

    def test_missing_pss_is_not_zero_or_a_partial_total(self):
        with (patch.object(collector, "tree", return_value=ACTIVE),
              patch.object(collector, "pss", side_effect=[0, 5, None, 10] * 2),
              self.assertRaisesRegex(RuntimeError, "Incomplete PSS")):
            collector.measure(1, "blank", 1)
        row, = self.rows()
        self.assertIsNone(row["total_pss_kib"])
        self.assertEqual(row["processes"][0]["pss_kib"], 0)
        self.assertIsNone(row["processes"][2]["pss_kib"])

    def test_active_requires_a_helper_and_churn_never_produces_idle_zeros(self):
        with patch.object(collector, "tree", return_value=DESKTOP), patch.object(collector, "pss", return_value=1):
            with self.assertRaisesRegex(RuntimeError, "Unexpected desktop"):
                collector.measure(1, "active", 1, 10)
        with patch.object(collector, "tree", side_effect=[DESKTOP, ACTIVE] * 3):
            with self.assertRaisesRegex(RuntimeError, "No stable process tree"):
                collector.measure(1, "blank", 1)
        self.assertEqual(self.rows(), [])

    def test_a_retry_cannot_hide_a_helper_seen_while_closed_or_a_missing_standalone_root(self):
        with (patch.object(collector, "tree", side_effect=[DESKTOP, ACTIVE, DESKTOP, DESKTOP, DESKTOP]),
              patch.object(collector, "helper_tree", side_effect=[set(), {(11, 2), (12, 3)}]),
              self.assertRaisesRegex(RuntimeError, "Unexpected desktop")):
            collector.measure(1, "enabled-but-closed", 1, 10)
        replaced = {**DESKTOP, (11, 5): ("QuireHut", 0, 10)}
        with (patch.object(collector, "tree", side_effect=[ACTIVE, replaced]),
              patch.object(collector, "helper_tree", side_effect=[{(11, 2), (12, 3)}, {(11, 5)}]),
              self.assertRaisesRegex(RuntimeError, "same Browser")):
            collector.measure(1, "active", 1, 10, settle=1)
        with (patch.object(collector, "tree", return_value=DESKTOP), patch.object(collector, "x", return_value=""),
              self.assertRaisesRegex(RuntimeError, "visible desktop")):
            collector.measure(1, "disabled-after-use", 1, 10)
        with patch.object(collector, "tree", return_value=DESKTOP), self.assertRaisesRegex(RuntimeError, "Browser exited"):
            collector.measure(1, "blank", 1, helper_pid=11)
        self.assertEqual(self.rows(), [])

    def test_idle_counters_cover_only_the_stable_window_and_weight_elapsed_time(self):
        middle = {(10, 1): ("QuireHut", 103, 1)}
        end = {(10, 1): ("QuireHut", 118, 1)}
        with (patch.object(collector, "tree", side_effect=[{}, DESKTOP, middle, end, end]),
              patch.object(collector, "pss", side_effect=[40, 35]),
              patch.object(collector, "write_bytes", side_effect=[4096, 12288]),
              patch.object(os, "sysconf", return_value=100),
              patch.object(collector, "monotonic", side_effect=[0, 1, 2, 5])):
            collector.measure(1, "blank", 2)
        row, = self.rows()
        self.assertEqual(row["discarded_samples"], 1)
        self.assertEqual(row["cpu_percent_one_core"], [3, 5])
        self.assertEqual(row["sample_seconds"], [1, 3])
        self.assertEqual(row["mean_cpu_percent_one_core"], 4.5)
        self.assertEqual(row["write_bytes"], 8192)
        self.assertEqual(row["pss_change_kib"], -5)

    def test_missing_or_decreasing_write_counters_are_not_zero_writes(self):
        for counters in ([None, 100], [100, None], [100, 99], [100, 100]):
            with (self.subTest(counters=counters), patch.object(collector, "tree", return_value=DESKTOP),
                  patch.object(collector, "pss", return_value=1),
                  patch.object(collector, "write_bytes", side_effect=counters)):
                collector.measure(1, "blank", 1)
                self.assertEqual(self.rows()[-1]["write_bytes"], 0 if counters == [100, 100] else None)

    def test_cleanup_reports_an_adopted_survivor_but_not_a_reused_pid(self):
        survivor = {**DESKTOP, (12, 3): ("WebKit", 10, 1)}
        reused = {**DESKTOP, (12, 4): ("Worker", 0, 10)}
        with (patch.object(collector, "tree", side_effect=[survivor, reused]),
              patch.object(collector, "helper_tree", return_value=set()),
              self.assertRaisesRegex(RuntimeError, "survived")):
            collector.check_exit(1, [5, 30], "whole-app", {(12, 3)}, app_pid=10)
        first, later = self.rows()
        self.assertEqual(first["remaining"], [{"pid": 12, "name": "WebKit"}])
        self.assertEqual(later["remaining"], [])

    def test_cleanup_cannot_clear_an_unseen_orphan_or_restarted_browser(self):
        orphan = {**DESKTOP, (14, 6): ("WebKit", 0, 1)}
        restart = {**DESKTOP, (15, 7): ("QuireHut", 0, 10)}
        with (patch.object(collector, "tree", side_effect=[orphan, restart, DESKTOP]),
              patch.object(collector, "helper_tree", side_effect=[set(), {(15, 7)}, set()]),
              self.assertRaisesRegex(RuntimeError, "survived")):
            collector.check_exit(1, [5, 30, 60], "whole-app", {(11, 2)}, app_pid=10)
        first, second, last = self.rows()
        self.assertEqual(first["unattributed"], [{"pid": 14, "name": "WebKit"}])
        self.assertEqual(second["remaining"], [{"pid": 15, "name": "QuireHut"}])
        self.assertEqual(last["requested_seconds"], 60)
        self.assertEqual(last["remaining"], [])

    def test_footprint_uses_the_installed_tree_not_just_the_binary_and_never_launches_it(self):
        with TemporaryDirectory() as folder, patch.object(subprocess, "Popen") as launch:
            root = Path(folder, "installed")
            root.mkdir()
            binary = root / "QuireHut"
            binary.write_bytes(b"app")
            (root / "assets").mkdir()
            (root / "assets/guide").write_bytes(b"guide")
            os.link(binary, root / "alias")
            installer = Path(folder, "installer")
            installer.write_bytes(b"trial")
            (root / "outside").symlink_to(installer)
            with self.assertRaisesRegex(ValueError, "outside"):
                collector.footprint(binary, binary, root)
            with self.assertRaisesRegex(ValueError, "inside"):
                collector.footprint(installer, installer, root)
            with patch.object(sys, "argv", [str(script), str(binary), "--footprint", str(installer), str(root)]):
                collector.main()
            self.probe.assert_not_called()
            launch.assert_not_called()
        row, = self.rows()
        self.assertEqual(row["executable_bytes"], 3)
        self.assertEqual(row["installer_bytes"], 5)
        self.assertEqual(row["installed_bytes"], 8)
        self.assertFalse(row["package_evidence"])


if __name__ == "__main__":
    unittest.main()
