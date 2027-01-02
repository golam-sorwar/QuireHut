"""Measure the standalone helper or the whole app on an isolated Linux X11 display.

Run with xdotool on PATH and 100% scaling. The default opens the normal
toolbar and tests lazy tabs without making requests. --project checks two
synthetic roles against a local server. Add --reset-session to exercise the
trusted session reset controls. --draft verifies native leave warnings on a
local project. All of these and --fixtures need browser-fixtures. --links takes the
JSON lines log of a running browser-fixture.py --https in a disposable
network namespace. Use the isolated setup in that script at 100% scale.
Transition times include X11 input delivery and native window-title observation.
Neither the readiness handshake nor a title change measures time to first paint.
Output is JSON lines. A cycle includes a full restart. Examples:

    python3 scripts/measure-browser.py target/debug/QuireHut --build debug --cycles 30
    python3 scripts/measure-browser.py target/debug/QuireHut --build debug --whole-app --settle 15 --samples 60
    python3 scripts/measure-browser.py installed/bin/QuireHut --footprint trial.deb installed

--footprint only counts logical bytes in a separate installer and a dedicated
installation tree. It skips symbolic links, counts hard links once and does
not launch the binary or verify that it came from the installer.
--settle waits before each sample series. CPU is time-weighted over stable
processes. write_bytes is Linux storage accounting over that interval, not
application bytes or a trace. Short-lived processes may escape observation.
Use --each to check every exit at 5, 30 and 60 seconds, not just the last.

Use a matching checkout and a local browser-reader or project-preview trial.
Public release packages keep Browser off and cannot supply these measurements.
--build is only an operator label, never package or debug-profile proof. The
executable's --browser-build-info must report a compatible trial mode; it does
not certify the native runtime gate. For --whole-app use a private desktop
session with no running instance and external networking blocked. Follow the
prompts on stderr. Each cycle uses a fresh disabled profile. Enabled samples
require the explicit opt-in stamp written by Manage Features.
Return to Home between changes. The helper subtree is included in whole-app
totals. Later whole-app PSS deltas use the same cycle's enabled-but-closed
reading, not the subtree size. Unattributed orphans invalidate cleanup.
The app owns the readiness pipe, so its helper handshake is not timed here.
"""
import argparse
import ctypes
import json
import os
import platform
import select
import shutil
import stat
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from time import monotonic, sleep


def report(scope="standalone-helper", **values):
    print(json.dumps(dict(scope=scope, **values)), flush=True)


def tree():
    # The benchmark is a child subreaper. Detached grandchildren stay visible
    # here after WebKit's launcher or the window process exits.
    children = {}
    for path in Path("/proc").glob("[0-9]*/stat"):
        try:
            line = path.read_text(errors="replace")
        except (FileNotFoundError, ProcessLookupError, PermissionError):
            continue
        name, fields = line.rsplit(")", 1)
        fields = fields.split()
        if fields[0] == "Z":
            continue
        key = (int(path.parent.name), int(fields[19]))
        parent = int(fields[1])
        entry = name.split("(", 1)[1], int(fields[11]) + int(fields[12]), parent
        children.setdefault(parent, []).append((key, entry))
    parents = [os.getpid()]
    result = {}
    while parents:
        for key, entry in children.pop(parents.pop(), []):
            parents.append(key[0])
            result[key] = entry
    return result


def counter(pid, file, label):
    try:
        for line in Path("/proc", str(pid), file).read_text().splitlines():
            if line.startswith(label):
                return int(line.split()[1])
    except (OSError, IndexError, ValueError):
        pass
    return None


def pss(pid):
    return counter(pid, "smaps_rollup", "Pss:")


def write_bytes(pid):
    return counter(pid, "io", "write_bytes:")


def descendants(snapshot, tracked):
    # Only extend a branch if both PID and start tick still match. tree()
    # visits parents before children, including after a launcher exits.
    parents = set()
    for key, (_, _, parent) in snapshot.items():
        if parent in parents:
            tracked.add(key)
        if key in tracked:
            parents.add(key[0])


def outside_desktop(snapshot, app_pid):
    desktop = {key for key in snapshot if key[0] == app_pid}
    if not desktop:
        raise RuntimeError("Desktop exited during measurement")
    descendants(snapshot, desktop)
    return snapshot.keys() - desktop


def helper_tree(snapshot, app_pid):
    # The desktop launches its own executable with exactly this one argument.
    # Process names alone cannot distinguish it from the desktop or WebKit.
    helpers = set()
    for key, (_, _, parent) in snapshot.items():
        if parent == app_pid:
            with Path("/proc", str(key[0]), "cmdline").open("rb") as stream:
                args = stream.read(8192).rstrip(b"\0").split(b"\0")
            if args[1:] == [b"--offline-browser"]:
                helpers.add(key)
    descendants(snapshot, helpers)
    return helpers


def check_feature(registry, stage):
    expected = "disabled" if stage in ("never-enabled", "disabled-after-use") else "ready"
    with registry.open("rb") as file:
        choices = json.loads(file.read(512))
    if (not isinstance(choices, dict) or choices.get("schema") != 1
            or not isinstance(choices.get("version"), str) or not choices["version"]
            or choices.get("browser") not in ("ready", "disabled")):
        raise RuntimeError(f"Expected Browser to be {expected} for {stage}: invalid feature settings")
    state = choices["browser"]
    if state != expected:
        raise RuntimeError(f"Expected Browser to be {expected} for {stage}")


def measure(cycle, stage, samples, app_pid=None, *, settle=0, baseline=None, helper_pid=None, registry=None):
    active_root = None

    def snapshot():
        # A lifecycle violation is not ordinary churn: a retry could hide a
        # Browser that appeared briefly while it was supposed to be closed.
        nonlocal active_root
        if registry is not None:
            check_feature(registry, stage)
        observed = tree()
        if helper_pid is not None and not any(pid == helper_pid for pid, _ in observed):
            raise RuntimeError(f"Browser exited while measuring {stage}")
        helpers = helper_tree(observed, app_pid) if app_pid else set()
        if app_pid and (outside_desktop(observed, app_pid) or bool(helpers) != (stage == "active")):
            raise RuntimeError(f"Unexpected desktop or Browser process state for {stage}")
        if helpers:
            roots = [key for key in helpers if observed[key][2] == app_pid]
            if len(roots) != 1 or (active_root is not None and roots[0] != active_root):
                raise RuntimeError("Expected the same Browser throughout the active sample")
            active_root = roots[0]
        return observed, helpers

    # Reject samples spanning process churn instead of silently counting only
    # the processes that survived the sampling interval.
    if settle:
        snapshot()
        sleep(settle)
    cpu = []
    intervals = []
    before, _ = snapshot()
    start = monotonic()
    for attempt in range(samples + 4):
        if not cpu:
            initial = {key: (pss(key[0]), write_bytes(key[0])) for key in before}
        sleep(1)
        after, helpers = snapshot()
        end = monotonic()
        if before and before.keys() == after.keys() and all(before[p][2] == after[p][2] for p in after):
            scale = 100 / os.sysconf("SC_CLK_TCK") / (end - start)
            intervals.append(end - start)
            cpu.append({p: scale * (after[p][1] - before[p][1]) for p in after})
            if len(cpu) == samples:
                break
        else:
            cpu.clear()
            intervals.clear()
        before, start = after, end
    else:
        raise RuntimeError(f"No stable process tree for {stage}")
    processes = {}
    for key, (name, _, _) in after.items():
        size, previous = initial[key]
        current = write_bytes(key[0])
        written = None if previous is None or current is None or current < previous else current - previous
        processes[key] = dict(pid=key[0], name=name, start_pss_kib=size, pss_kib=pss(key[0]), write_bytes=written,
                              cpu_percent_one_core=[round(row[key], 3) for row in cpu])
    final, final_helpers = snapshot()
    if final_helpers != helpers or final.keys() != after.keys() or any(final[p][2] != after[p][2] for p in after):
        raise RuntimeError(f"Process tree changed while measuring {stage}")

    def totals(keys):
        def total(field):
            values = [processes[key][field] for key in keys]
            return None if None in values else sum(values)

        first, last = total("start_pss_kib"), total("pss_kib")
        rates = [sum(row[k] for k in keys) for row in cpu]
        mean = sum(rate * seconds for rate, seconds in zip(rates, intervals)) / sum(intervals)
        return dict(cpu_percent_one_core=[round(rate, 3) for rate in rates], mean_cpu_percent_one_core=round(mean, 3),
                    start_pss_kib=first, total_pss_kib=last, write_bytes=total("write_bytes"),
                    pss_change_kib=None if first is None or last is None else last - first)

    details = {}
    total = totals(processes)
    if app_pid:
        if active_root and not visible_window(active_root[0], BLANK):
            raise RuntimeError("Expected one visible Browser with a blank tab")
        if not active_root and not visible_window(app_pid, "QuireHut"):
            raise RuntimeError("Expected a visible desktop while Browser is closed")
        details = dict(scope="whole-app", helper_pids=sorted(pid for pid, _ in helpers),
                       helper_subtree=totals(helpers) if helpers else None)
        if baseline is not None and total["total_pss_kib"] is not None:
            details["pss_vs_enabled_closed_kib"] = total["total_pss_kib"] - baseline
    report(cycle=cycle, stage=stage, processes=list(processes.values()), settle_seconds=settle,
           sample_seconds=[round(t, 6) for t in intervals], discarded_samples=attempt + 1 - samples, **details, **total)
    if total["pss_change_kib"] is None:
        raise RuntimeError("Incomplete PSS. Check access to /proc/*/smaps_rollup.")
    return helpers, total["total_pss_kib"]


def x(*args, search=False):
    result = subprocess.run(["xdotool", *args], stdout=subprocess.PIPE, timeout=4)
    if result.returncode and not (search and result.returncode == 1):
        raise RuntimeError(f"xdotool {args[0]} failed")
    return result.stdout.decode(errors="replace").strip()


def visible_window(pid, title):
    window = x("search", "--onlyvisible", "--all", "--pid", str(pid), "--name", f"^{title}$", search=True)
    return window if window.isdigit() else None


# Only browser-fixtures builds count the pages in the title.
BLANK = "(QuireHut Browser · New tab · 0 loaded · 0 unloaded|New tab · QuireHut Browser)"


def check_window(process, page, count, unloaded=0):
    title = BLANK if (page, count, unloaded) == ("New tab", 0, 0) else \
        f"QuireHut Browser · {page} · {count} loaded · {unloaded} unloaded"
    if count is None:
        title = f"{page} · QuireHut Browser"
    deadline = monotonic() + 10
    while monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError(f"Browser exited with {process.returncode}")
        window = visible_window(process.pid, title)
        if window:
            return window
        sleep(0.02)
    raise RuntimeError(f"Did not observe {page}, {count} loaded, {unloaded} unloaded")


def check_exit(cycle, delays, scope="standalone-helper", tracked=None, app_pid=None):
    start = monotonic()
    survivors = False
    for delay in delays:
        sleep(max(0, start + delay - monotonic()))
        # Don't reap the main app while waiting for its Browser children.
        if tracked is None:
            while True:
                try:
                    if not os.waitpid(-1, os.WNOHANG)[0]:
                        break
                except ChildProcessError:
                    break
        snapshot = tree()
        unknown = set()
        if tracked is not None:
            # A new Browser or a child adopted between polls need not share
            # any PID with the last observed Browser tree.
            tracked.update(helper_tree(snapshot, app_pid))
            descendants(snapshot, tracked)
            unknown = outside_desktop(snapshot, app_pid) - tracked
        left = [{"pid": key[0], "name": name} for key, (name, _, _) in snapshot.items()
                if tracked is None or key in tracked]
        report(scope=scope, cycle=cycle, stage="closed" if tracked is None else "helper-cleanup",
               requested_seconds=delay, seconds=round(monotonic() - start, 3), remaining=left,
               unattributed=[{"pid": key[0], "name": snapshot[key][0]} for key in sorted(unknown)])
        survivors |= bool(left or unknown)
    if survivors:
        raise RuntimeError("Descendants survived shutdown at a cleanup check")


def production_check(process, window, cycle, sample):
    """Prove the toolbar handles input, including a return to the correct neighbour."""
    count = 0 if x("getwindowname", window).startswith("QuireHut Browser · ") else None

    def transition(key, page):
        begin = monotonic()
        x("key", key)
        check_window(process, page, count)
        return round((monotonic() - begin) * 1000)

    transition("ctrl+h", "Library")
    transition("Escape", "New tab")
    opened = transition("ctrl+shift+p", "Private tab")
    regular = transition("ctrl+1", "New tab")
    private = transition("ctrl+2", "Private tab")
    report(cycle=cycle, stage="switch", open_private_ms=opened,
           to_regular_ms=regular, to_private_ms=private)
    sample("two-blank-tabs")
    transition("ctrl+t", "New tab")
    recovered = transition("ctrl+w", "Private tab")
    transition("ctrl+w", "New tab")
    transition("ctrl+shift+a", "Resources")
    transition("Escape", "New tab")
    report(cycle=cycle, stage="return-to-neighbour", recovered_ms=recovered)
    # A full-height new tab must not turn its previous height into a minimum.
    x("windowsize", window, "560", "400")
    deadline = monotonic() + 3
    while not {"WIDTH=560", "HEIGHT=400"}.issubset(x("getwindowgeometry", "--shell", window).splitlines()):
        if monotonic() >= deadline:
            raise RuntimeError("The new tab could not shrink to 560 × 400")
        sleep(0.05)
    report(cycle=cycle, stage="new-tab-resize", width=560, height=400)


def approve_destination():
    # The review heading precedes Cancel, privacy details and the primary action.
    x("key", "Tab", "Tab", "Tab", "Return")


def project_check(process, window, cycle, reset, draft):
    """Exercise two live stores through the native UI on an isolated display."""
    def click(left, top):
        x("mousemove", "--window", window, str(left), str(top), "click", "1")

    fixture = Path(__file__).with_name("browser-fixture.py")
    # Keep the test server out of process-tree memory samples. Its log contains
    # only synthetic roles, never credentials or arbitrary request strings.
    with subprocess.Popen([sys.executable, str(fixture)], stdout=subprocess.PIPE, bufsize=0) as server:
        def receive(stage):
            if not select.select([server.stdout], [], [], 10)[0]:
                raise RuntimeError(f"No project response for {stage}")
            line = server.stdout.readline()
            if not line:
                raise RuntimeError("Local project exited early")
            event = json.loads(line)
            if event["stage"] != stage:
                raise RuntimeError(f"Expected {stage}, received {event['stage']}")
            return event

        def verify(role, reload=False):
            if reload:
                receive("page")
            event = receive("state")
            if not event["match"] or any(event[key] != role for key in ("cookie", "storage", "database", "server")):
                raise RuntimeError(f"Project did not retain {role} across its stores")
            report(cycle=cycle, **event)
            # The event is logged just before the response enables the buttons.
            sleep(0.25)

        def check_draft():
            receive("draft")
            sleep(0.7)
            click(100, 215)
            # A shortcut for a missing tab must leave the editor focused.
            x("key", "ctrl+2")
            x("type", "--delay", "30", "Draft")
            for answer in ("Return", "Escape", "Leave"):
                click(104, 304)
                deadline = monotonic() + 5
                while monotonic() < deadline:
                    dialog = x("search", "--onlyvisible", "--all", "--pid", str(process.pid),
                               "--name", "^Unsaved changes$", search=True)
                    if dialog:
                        break
                    sleep(0.05)
                else:
                    raise RuntimeError(f"No native leave warning for {answer}")
                x("windowfocus", "--sync", dialog)
                if select.select([server.stdout], [], [], 0.2)[0]:
                    raise RuntimeError("Draft navigated before a decision")
                if answer == "Leave":
                    x("key", "Tab", "Return")
                    verify("Guest", reload=True)
                else:
                    x("key", answer)
                    if select.select([server.stdout], [], [], 0.4)[0]:
                        raise RuntimeError(f"Draft navigated after {answer}")
                    if x("search", "--onlyvisible", "--all", "--pid", str(process.pid),
                         "--name", "^Unsaved changes$", search=True):
                        raise RuntimeError(f"Leave warning remained after {answer}")
                    x("windowfocus", "--sync", window)
            report(cycle=cycle, stage="draft", stayed=["Return", "Escape"], left=True)

        def approve(count):
            # Never send an approval key in a build offering only external open.
            check_window(process, "Review project", count)
            sleep(0.25)
            if select.select([server.stdout], [], [], 0)[0]:
                raise RuntimeError("Project contacted before confirmation")
            begin = monotonic()
            approve_destination()
            check_window(process, "Project session", count + 1)
            report(cycle=cycle, stage="project-open", session=count + 1,
                   view_created_ms=round((monotonic() - begin) * 1000))
            if draft:
                check_draft()
            else:
                verify("Guest", reload=True)

        def reset_second(confirm):
            # Two ordinary tabs. Filter by the temporary name, then traverse
            # Switch, Move left, Pin, Session without relying on row widths.
            click(950, 84)
            check_window(process, "Resources", 2)
            sleep(0.35)
            x("type", "--delay", "18", "Session 2")
            x("key", "Down", "Tab", "Tab", "Tab", "Return")
            sleep(0.25)
            x("key", "Tab", "Tab", "Tab", "Return")
            sleep(0.35)
            if confirm:
                x("key", "Tab", "Return")
                check_window(process, "New tab", 1)
            else:
                x("key", "Escape")
                sleep(0.25)
                click(950, 84)
                check_window(process, "Project session", 2)
            sleep(0.25)

        try:
            address = receive("ready")["url"]
            if draft:
                address = address.removesuffix("/class") + "/draft"
            click(350, 84)
            x("key", "ctrl+a")
            x("type", "--delay", "12", address)
            x("key", "Return")
            approve(0)
            if draft:
                return
            click(92, 224)
            verify("Admin")
            click(762, 84)
            approve(1)
            click(224, 224)
            verify("Student")
            click(488, 224)
            verify("Student", reload=True)
            # Move keyboard focus back from the project into trusted controls.
            click(350, 84)
            x("key", "ctrl+1")
            sleep(0.25)
            click(488, 224)
            verify("Admin", reload=True)
            click(356, 224)
            verify("Guest")
            click(350, 84)
            x("key", "ctrl+2")
            sleep(0.25)
            click(488, 224)
            verify("Student", reload=True)
            if reset:
                click(350, 84)
                x("key", "ctrl+1")
                sleep(0.25)
                click(92, 224)
                verify("Admin")
                click(350, 84)
                x("key", "ctrl+2")
                sleep(0.25)
                reset_second(False)
                click(488, 224)
                verify("Student", reload=True)
                reset_second(True)
                # Returning from a focused page to the blank tab must leave the
                # keyboard working without a click to focus the address bar.
                x("key", "ctrl+1")
                check_window(process, "Project session", 1)
                click(180, 160)
                x("key", "ctrl+2")
                check_window(process, "New tab", 1)
                x("type", "--delay", "30", "replace me")
                x("key", "ctrl+l")
                x("type", "--delay", "12", address)
                x("key", "Return")
                approve(1)
                click(350, 84)
                x("key", "ctrl+1")
                sleep(0.25)
                click(488, 224)
                verify("Admin", reload=True)
                report(cycle=cycle, stage="session-reset", cancelled="Student", reset="Guest", retained="Admin")
            if select.select([server.stdout], [], [], 0.5)[0]:
                raise RuntimeError("Unexpected traffic after the project check")
            report(cycle=cycle, stage="isolated-project", roles=2, secondary_requests=0)
        finally:
            server.terminate()


def link_check(process, window, cycle, log):
    """Use only the HTTPS acceptance server in a loopback-only namespace."""
    import socket
    host = "sample.example.org"
    address = f"https://{host}/class"
    if {name for _, name in socket.if_nameindex()} != {"lo"} or socket.gethostbyname(host) != "93.184.216.34":
        raise RuntimeError("Use the isolated HTTPS fixture described in browser-fixture.py")

    def click(left, top, button=1):
        x("mousemove", "--window", window, str(left), str(top), "click", str(button))

    def expect(page, count):
        check_window(process, page, count)
        sleep(0.3)

    def events():
        # The server appends a line at a time. Only inspect complete records.
        data = log.read_text().rpartition("\n")[0]
        rows = [json.loads(line) for line in data.splitlines()]
        if not rows or rows[0].get("url") != address or any(r["stage"] == "unexpected" for r in rows):
            raise RuntimeError("Wrong fixture or unexpected network activity")
        return [r for r in rows if r["stage"] in ("page", "state")]

    def unchanged():
        if events() != accepted:
            raise RuntimeError("A link sent a request before approval")

    def role(name, opened=False):
        start = monotonic()
        while monotonic() - start < 10:
            rows = events()[len(accepted):]
            if rows and rows[-1]["stage"] == "state":
                break
            sleep(0.05)
        else:
            raise RuntimeError(f"Timed out waiting for {name}")
        if opened and (rows[0].get("site") != "sample" or rows[0].get("method") != "GET"):
            raise RuntimeError("Wrong destination or method")
        if len(rows) != 1 + int(opened) or not rows[-1]["match"] or any(
            rows[-1][key] != name for key in ("cookie", "storage", "database", "server")
        ):
            raise RuntimeError(f"Wrong store or request count for {name}")
        accepted.extend(rows)
        sleep(0.3)

    def visit(private):
        click(350, 84)
        x("key", "ctrl+a")
        x("type", "--delay", "12", address)
        x("key", "Return")
        expect("Private tab" if private else "New tab", 2 if private else 0)
        unchanged()
        approve_destination()
        expect("Website", 3 if private else 1)
        role("Guest", opened=True)

    accepted = events()
    if cycle == 1 and accepted:
        raise RuntimeError("Start the links test with a fresh HTTPS fixture log")
    visit(False)
    click(92, 224)
    role("Admin")
    click(756, 538, 2)  # A restricted query must not leave this tab.
    expect("Website", 1)
    unchanged()
    click(622, 447, 3)
    sleep(0.35)
    x("key", "Down", "Return")
    expect("Review link", 1)
    unchanged()
    x("key", "Escape")
    expect("Website", 1)
    unchanged()
    x("mousemove", "--window", window, "622", "447", "keydown", "ctrl", "click", "1", "keyup", "ctrl")
    expect("Review link", 1)
    unchanged()
    approve_destination()
    expect("Website", 2)
    role("Guest", opened=True)
    click(224, 224)
    role("Student")
    x("key", "ctrl+1")
    sleep(0.4)
    click(488, 224)
    role("Admin", opened=True)
    x("key", "ctrl+shift+p")
    expect("Private tab", 2)
    visit(True)
    click(224, 224)
    role("Student")
    click(622, 447, 2)
    expect("Review private link", 3)
    unchanged()
    approve_destination()
    expect("Website", 4)
    role("Guest", opened=True)
    unchanged()
    report(cycle=cycle, stage="link-review", retained="Admin", fresh="Guest", private_fresh="Guest")


def trial_profile(home, *, enabled=False):
    # features.rs stores a 512-byte schema-1 header followed by the offline
    # guide. Seed only a new disposable profile; all later changes use the UI.
    desktop = Path(__file__).resolve().parents[1] / "apps/desktop"
    identifier = json.loads((desktop / "src-tauri/tauri.conf.json").read_text())["identifier"]
    version = json.loads((desktop / "package.json").read_text())["version"]
    registry = Path(home, ".config", identifier, "features", "registry")
    registry.parent.mkdir(mode=0o700, parents=True)
    choices = {"schema": 1, "version": version + ("+browser-opt-in" if enabled else ""),
               "browser": "ready" if enabled else "disabled",
               "writing-assistant": "setup", "sample-guide": "ready"}
    with registry.open("xb") as file:
        file.write(json.dumps(choices).encode().ljust(512))
        file.write((desktop / "src-tauri/src/browser-guide.txt").read_bytes())
    return registry


def whole_app(options, cycle, env, delays):
    registry = trial_profile(env["HOME"])
    start = monotonic()
    process = subprocess.Popen([options.executable], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, env=env)
    baseline = None

    def sample(stage, instruction):
        print(f"{instruction} Press Enter here when ready.", file=sys.stderr, flush=True)
        input()
        if process.poll() is not None:
            raise RuntimeError("Desktop exited before sampling")
        return measure(cycle, stage, options.samples, process.pid, settle=options.settle,
                       baseline=baseline, registry=registry)

    try:
        while not visible_window(process.pid, "QuireHut"):
            if process.poll() is not None or monotonic() - start > 30:
                raise RuntimeError("Did not observe the main window")
            sleep(0.02)
        report(scope="whole-app", cycle=cycle, stage="desktop-window", controls_ready_ms=None,
               visible_title_ms=round((monotonic() - start) * 1000), first_paint_ms=None,
               profile="seeded-disabled")
        sample("never-enabled", "Wait for Home. Leave Browser disabled.")
        _, baseline = sample("enabled-but-closed", "Enable Browser in Manage Features. Return to Home without opening it.")
        tracked, _ = sample("active", "Open Browser and leave the new tab blank.")
        print("Close only Browser now. Waiting for its process to exit.", file=sys.stderr, flush=True)
        deadline = monotonic() + 120
        while True:
            snapshot = tree()
            descendants(snapshot, tracked)
            if process.poll() is not None:
                raise RuntimeError("Desktop exited with Browser")
            if not any(key in tracked and entry[2] == process.pid for key, entry in snapshot.items()):
                break
            if monotonic() > deadline:
                raise RuntimeError("Browser did not exit")
            sleep(0.05)
        check_exit(cycle, delays, "whole-app", tracked, process.pid)
        sample("closed-again", "Return to Home. Leave Browser enabled.")
        sample("disabled-after-use", "Disable Browser in Manage Features and return to Home.")
        print("Quit QuireHut now.", file=sys.stderr, flush=True)
        if process.wait(timeout=120):
            raise RuntimeError(f"Desktop exited with {process.returncode}")
    finally:
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
    check_exit(cycle, delays, "whole-app")


def run(options, cycle, home):
    # Match the native launch boundary. Keep loader paths for an extracted
    # test runtime, without inheriting account or credential variables.
    keys = ("HOME", "LANG", "LC_ALL", "DISPLAY", "XAUTHORITY", "XDG_RUNTIME_DIR",
            "DBUS_SESSION_BUS_ADDRESS", "XDG_DATA_DIRS", "WEBKIT_DISABLE_DMABUF_RENDERER",
            "LD_LIBRARY_PATH", "WEBKIT_EXEC_PATH", "GIO_MODULE_DIR", "GSETTINGS_SCHEMA_DIR")
    env = {key: os.environ[key] for key in keys if key in os.environ}
    env["PATH"] = "/usr/bin:/bin"
    env["HOME"] = home
    delays = options.after if cycle == options.cycles or options.each else [1]
    if options.whole_app:
        env["HOME"] = str(Path(home, str(cycle)))
        return whole_app(options, cycle, env, delays)
    registry = trial_profile(Path(home, str(cycle)), enabled=True)
    env["QUIREHUT_BROWSER_HOME"] = str(registry.parent.parent / "browser")
    start = monotonic()
    process = subprocess.Popen([options.executable, "--offline-browser"], stdin=subprocess.PIPE,
                               stdout=subprocess.PIPE, env=env)

    def sample(stage):
        measure(cycle, stage, options.samples, settle=options.settle, helper_pid=process.pid)

    try:
        process.stdin.write(b"quirehut-browser-v1\n")
        process.stdin.flush()
        if not select.select([process.stdout], [], [], 12)[0] or os.read(process.stdout.fileno(), 6) != b"ready\n":
            raise RuntimeError("The Browser helper failed the startup handshake")
        ready = monotonic()
        window = check_window(process, "New tab", 0)
        controls = round((ready - start) * 1000)
        report(cycle=cycle, stage="controls", startup_ms=controls, controls_ready_ms=controls, first_paint_ms=None,
               visible_title_ms=round((monotonic() - start) * 1000))
        x("windowfocus", "--sync", window)
        sample("blank")

        if options.links:
            link_check(process, window, cycle, options.links)
            sample("four-web-sessions")
        elif options.project or options.draft:
            project_check(process, window, cycle, options.reset_session, options.draft)
            sample("after-draft" if options.draft else "two-project-sessions")
        elif options.fixtures:
            def open_tab(page, count):
                x("mousemove", "--window", window, "350", "84", "click", "1", "key", "ctrl+a")
                x("type", "--delay", "18", page.lower())
                begin = monotonic()
                x("key", "Return")
                check_window(process, page, count)
                return round((monotonic() - begin) * 1000)

            open_tab("Admin", 1)
            open_tab("Student", 2)
            open_tab("Guide", 3)
            open_tab("Admin", 3)
            sample("two-roles-and-guide")
            x("key", "ctrl+shift+a")
            check_window(process, "Resources", 3)
            x("key", "alt+u")
            check_window(process, "Resources", 2, 1)
            x("key", "Escape")
            check_window(process, "Admin", 2, 1)
            sample("guide-unloaded")
            report(cycle=cycle, stage="restore", view_created_ms=open_tab("Guide", 3))
            sample("guide-restored")

            # A blank tab has no selected page. Panel commands must not
            # implicitly select a page, dismiss the panel or reopen it on Escape.
            x("mousemove", "--window", window, "350", "84", "click", "1", "key", "ctrl+t")
            check_window(process, "New tab", 3)
            x("key", "ctrl+h")
            check_window(process, "Library", 3)
            x("key", "Escape")
            check_window(process, "New tab", 3)
            x("key", "ctrl+shift+a")
            check_window(process, "Resources", 3)
            x("key", "alt+u")
            check_window(process, "Resources", 2, 1)
            x("key", "Escape")
            check_window(process, "New tab", 2, 1)
            report(cycle=cycle, stage="blank-tab-panels")
        else:
            production_check(process, window, cycle, sample)

        def reply(deadline):
            # Read exactly one short frame. A buffered readline can hide the
            # next heartbeat from select or block forever on a partial reply.
            line = bytearray()
            while len(line) < 64 and (left := deadline - monotonic()) > 0:
                if not select.select([process.stdout], [], [], left)[0]:
                    break
                byte = os.read(process.stdout.fileno(), 1)
                if not byte or byte == b"\n":
                    return bytes(line) if byte else None
                line.extend(byte)
            return None

        close = monotonic()
        process.stdin.write(b"prepare:1\n")
        process.stdin.flush()
        review = bool(options.project or options.draft or options.links)
        if review:
            if reply(close + 5) != b"close:1:asking":
                raise RuntimeError("Browser did not ask before ending temporary sessions")
            x("windowfocus", "--sync", window)
            x("key", "Tab", "Return")
        deadline = monotonic() + 5
        answer = reply(deadline)
        while review and answer == b"close:1:asking":
            answer = reply(deadline)
        if answer != b"close:1:clear":
            raise RuntimeError("Browser did not approve the close request")
        process.stdin.write(b"commit:1\n")
        process.stdin.flush()
        if reply(monotonic() + 5) != b"close:1:leaving":
            raise RuntimeError("Browser did not confirm shutdown")
        if process.wait(timeout=10):
            raise RuntimeError(f"Browser exited with {process.returncode}")
        report(cycle=cycle, stage="helper-exit", shutdown_ms=round((monotonic() - close) * 1000))
    finally:
        process.stdout.close()
        process.stdin.close()
        if process.poll() is None:
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
    check_exit(cycle, delays)


def browser_build_info(options):
    try:
        result = subprocess.run([options.executable, "--browser-build-info"], stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=True, timeout=10)
        info = json.loads(result.stdout)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        raise RuntimeError("Could not verify --browser-build-info. Use a matching local trial executable.") from error
    if not isinstance(info, dict) or info.get("os") != "linux" or info.get("mode") not in ("reader", "live"):
        raise RuntimeError("Browser is off, unavailable or unknown. Public packages keep Browser off; use a local trial.")
    features = info.get("features")
    if (not isinstance(features, dict)
            or any(type(features.get(key)) is not bool for key in ("browser-reader", "project-preview", "browser-fixtures"))
            or not features["browser-reader"]
            or (info["mode"] == "live") != features["project-preview"]):
        raise RuntimeError("Browser build information is inconsistent. Use a matching local trial executable.")
    if options.build in ("release", "packaged"):
        raise RuntimeError("A local Browser trial is not release or packaged evidence. Public packages keep Browser off.")
    if (options.project or options.draft or options.links) and info["mode"] != "live":
        raise RuntimeError("This workflow needs a local project-preview trial.")
    if (options.fixtures or options.project or options.draft or options.links) and not features["browser-fixtures"]:
        raise RuntimeError("This workflow reads the number of pages in the window title. Build with browser-fixtures too.")
    return info


def footprint(executable, installer, root):
    root = root.resolve(strict=True)
    installer = installer.resolve(strict=True)
    if not executable.is_file() or root not in executable.parents:
        raise ValueError("Expected the installed executable inside the installation directory.")
    if not installer.is_file() or root in installer.parents:
        raise ValueError("Expected a separate installer file outside the installation directory.")
    seen = set()
    size = 0
    pending = [root]
    while pending:
        for path in pending.pop().iterdir():
            entry = path.lstat()
            key = entry.st_dev, entry.st_ino
            if key in seen:
                continue
            seen.add(key)
            if stat.S_ISDIR(entry.st_mode):
                pending.append(path)
            elif stat.S_ISREG(entry.st_mode):
                size += entry.st_size
    report(scope="files", stage="footprint", package_evidence=False, executable_bytes=executable.stat().st_size,
           installer_bytes=installer.stat().st_size, installed_bytes=size)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("executable", type=Path)
    parser.add_argument("--build", choices=("debug", "release", "packaged"),
                        help="Operator label only, not proof. Public release/packaged Browser measurements are unavailable.")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--footprint", type=Path, nargs=2, metavar=("INSTALLER", "INSTALLED_ROOT"),
                      help="Measure files only, without launching the installed executable")
    mode.add_argument("--whole-app", action="store_true", help="Guide an operator through five desktop Browser states")
    mode.add_argument("--project", action="store_true", help="Use a Linux project-preview build and two local sign-ins")
    mode.add_argument("--links", type=Path, help="Read the isolated HTTPS fixture log during native link tests")
    mode.add_argument("--draft", action="store_true", help="Test a local draft in the Linux project preview")
    mode.add_argument("--fixtures", action="store_true", help="Exercise the browser-fixtures build's practice tabs")
    parser.add_argument("--reset-session", action="store_true", help="Test cancellation and reset in --project")
    parser.add_argument("--cycles", type=int, default=1)
    parser.add_argument("--settle", type=int, default=0, help="Seconds to wait before sampling each stage (default: 0)")
    parser.add_argument("--samples", type=int, default=1, help="One-second CPU samples per stage")
    parser.add_argument("--after", nargs="+", type=int, default=[5, 30, 60], help="Seconds after helper and app exit")
    parser.add_argument("--each", action="store_true", help="Use full cooldown after every cycle")
    args = parser.parse_args()
    if args.reset_session and not args.project:
        parser.error("--reset-session needs --project")
    try:
        args.executable = args.executable.resolve(strict=True)
        if args.footprint:
            return footprint(args.executable, *args.footprint)
    except (OSError, ValueError) as error:
        parser.error(str(error))
    if args.settle < 0:
        parser.error("Settling time cannot be negative.")
    if args.cycles < 1 or args.samples < 1 or args.after != sorted(set(args.after)) or args.after[0] < 1:
        parser.error("Use positive counts and increasing cooldown times.")
    if platform.system() != "Linux" or not shutil.which("xdotool") or not os.environ.get("DISPLAY"):
        parser.error("Run under isolated Linux X11 with xdotool installed.")
    if os.environ.get("WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS"):
        parser.error("WebKit sandboxing must be enabled.")
    try:
        info = browser_build_info(args)
    except RuntimeError as error:
        parser.error(str(error))
    # PR_SET_CHILD_SUBREAPER affects only this process and its own children.
    if ctypes.CDLL(None).prctl(36, 1, 0, 0, 0):
        parser.error("Cannot track adopted helper processes.")
    scope = "whole-app" if args.whole_app else "standalone-helper"
    report(scope=scope, stage="configuration", declared_build=args.build, kernel=platform.release(), machine=platform.machine(),
           measured_build="local-trial", package_evidence=False, browser_build_info=info,
           executable_bytes=args.executable.stat().st_size, cycles=args.cycles, project=args.project,
           fixtures=args.fixtures, draft=args.draft, links=bool(args.links), reset=args.reset_session,
           samples=args.samples, settle_seconds=args.settle, after=args.after, each=args.each)
    with TemporaryDirectory(prefix="qh-benchmark-") as home:
        for cycle in range(1, args.cycles + 1):
            try:
                run(args, cycle, home)
            except (OSError, RuntimeError, subprocess.TimeoutExpired, EOFError, ValueError) as error:
                report(scope=scope, cycle=cycle, stage="failed", reason=str(error))
                raise SystemExit(1) from error


if __name__ == "__main__":
    main()
