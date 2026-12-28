"""Measure the standalone offline helper on an isolated Linux X11 display.

Run with xdotool on PATH and 100% scaling. The trusted window title confirms
the view transitions. The optional project check additionally verifies synthetic
roles against the local fixture. Neither measures time to first paint.
Output is JSON lines. A cycle includes a full helper restart. Example:

    python3 scripts/measure-browser.py target/debug/QuireHut --cycles 30
"""
import argparse
import ctypes
import json
import os
import platform
import select
import shutil
import subprocess
import sys
from pathlib import Path
from time import monotonic, sleep


def report(**values):
    print(json.dumps(values), flush=True)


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
        entry = name.split("(", 1)[1], int(fields[11]) + int(fields[12])
        children.setdefault(int(fields[1]), []).append((key, entry))
    parents = [os.getpid()]
    result = {}
    while parents:
        for key, entry in children.pop(parents.pop(), []):
            parents.append(key[0])
            result[key] = entry
    return result


def pss(pid):
    try:
        for line in Path("/proc", str(pid), "smaps_rollup").read_text().splitlines():
            if line.startswith("Pss:"):
                return int(line.split()[1])
    except (PermissionError, ProcessLookupError, FileNotFoundError):
        pass
    return None


def measure(cycle, stage, samples):
    # Reject samples spanning process churn instead of silently counting only
    # the processes that survived the sampling interval.
    cpu = []
    before = tree()
    start = monotonic()
    for _ in range(samples + 4):
        sleep(1)
        after = tree()
        end = monotonic()
        if before and before.keys() == after.keys():
            ticks = sum(after[p][1] - before[p][1] for p in after)
            cpu.append(round(100 * ticks / os.sysconf("SC_CLK_TCK") / (end - start), 3))
            if len(cpu) == samples:
                break
        else:
            cpu.clear()
        before, start = after, end
    else:
        raise RuntimeError(f"No stable process tree for {stage}")
    processes = [{"pid": pid, "name": name, "pss_kib": pss(pid)}
                 for (pid, _), (name, _) in after.items()]
    if tree().keys() != after.keys():
        raise RuntimeError(f"Process tree changed while measuring {stage}")
    sizes = [item["pss_kib"] for item in processes]
    report(cycle=cycle, stage=stage, processes=processes, cpu_percent_one_core=cpu,
           total_pss_kib=None if None in sizes else sum(sizes))
    if None in sizes:
        raise RuntimeError("Incomplete PSS. Check access to /proc/*/smaps_rollup.")


def x(*args, search=False):
    result = subprocess.run(["xdotool", *args], stdout=subprocess.PIPE, timeout=4)
    if result.returncode and not (search and result.returncode == 1):
        raise RuntimeError(f"xdotool {args[0]} failed")
    return result.stdout.decode(errors="replace").strip()


def check_window(process, page, count, unloaded=0):
    pattern = f"^QuireHut Browser .*{page} .*{count} loaded .*{unloaded} unloaded$"
    deadline = monotonic() + 10
    while monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError(f"Browser exited with {process.returncode}")
        window = x("search", "--onlyvisible", "--all", "--pid", str(process.pid),
                   "--name", pattern, search=True)
        if window.isdigit():
            return window
        sleep(0.06)
    raise RuntimeError(f"Did not observe {page}, {count} loaded, {unloaded} unloaded")


def check_exit(cycle, delays):
    start = monotonic()
    for delay in delays:
        sleep(max(0, start + delay - monotonic()))
        while True:
            try:
                if not os.waitpid(-1, os.WNOHANG)[0]:
                    break
            except ChildProcessError:
                break
        left = [{"pid": pid, "name": name} for (pid, _), (name, _) in tree().items()]
        report(cycle=cycle, stage="closed", seconds=round(monotonic() - start, 3), remaining=left)
        if left:
            raise RuntimeError("Browser descendants survived shutdown")


def project_check(process, window, cycle):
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

        def approve(count):
            # Never send an approval key in a build offering only external open.
            check_window(process, "Review project", count)
            sleep(0.25)
            if select.select([server.stdout], [], [], 0)[0]:
                raise RuntimeError("Project contacted before confirmation")
            x("key", "Tab", "Return")
            check_window(process, "Project session", count + 1)
            verify("Guest", reload=True)

        try:
            address = receive("ready")["url"]
            click(350, 84)
            x("key", "ctrl+a")
            x("type", "--delay", "12", address)
            x("key", "Return")
            approve(0)
            click(92, 224)
            verify("Admin")
            click(762, 84)
            approve(1)
            click(224, 224)
            verify("Student")
            click(488, 224)
            verify("Student", reload=True)
            click(175, 30)
            sleep(0.25)
            click(488, 224)
            verify("Admin", reload=True)
            click(356, 224)
            verify("Guest")
            click(307, 30)
            sleep(0.25)
            click(488, 224)
            verify("Student", reload=True)
            if select.select([server.stdout], [], [], 0.5)[0]:
                raise RuntimeError("Unexpected traffic after the project check")
            report(cycle=cycle, stage="isolated-project", roles=2, secondary_requests=0)
        finally:
            server.terminate()


def run(options, cycle):
    start = monotonic()
    # Match the native launch boundary. Keep loader paths for an extracted
    # test runtime, without inheriting account or credential variables.
    keys = ("HOME", "LANG", "LC_ALL", "DISPLAY", "XAUTHORITY", "XDG_RUNTIME_DIR",
            "DBUS_SESSION_BUS_ADDRESS", "XDG_DATA_DIRS", "WEBKIT_DISABLE_DMABUF_RENDERER",
            "LD_LIBRARY_PATH", "WEBKIT_EXEC_PATH", "GIO_MODULE_DIR", "GSETTINGS_SCHEMA_DIR")
    env = {key: os.environ[key] for key in keys if key in os.environ}
    env["PATH"] = "/usr/bin:/bin"
    process = subprocess.Popen([options.executable, "--offline-browser"], stdin=subprocess.PIPE,
                               stdout=subprocess.PIPE, env=env)
    try:
        process.stdin.write(b"quirehut-browser-v1\n")
        process.stdin.flush()
        if not select.select([process.stdout], [], [], 12)[0] or os.read(process.stdout.fileno(), 6) != b"ready\n":
            raise RuntimeError("The Browser helper failed the startup handshake")
        ready = monotonic()
        window = check_window(process, "New tab", 0)
        report(cycle=cycle, stage="controls", startup_ms=round((ready - start) * 1000))
        x("windowfocus", "--sync", window)
        measure(cycle, "blank", options.samples)

        if options.project:
            project_check(process, window, cycle)
            measure(cycle, "two-project-sessions", options.samples)
        else:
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
            measure(cycle, "two-roles-and-guide", options.samples)
            x("mousemove", "--window", window, "950", "84", "click", "1")
            check_window(process, "Resources", 3)
            x("key", "alt+u")
            check_window(process, "Resources", 2, 1)
            x("key", "Escape")
            check_window(process, "Admin", 2, 1)
            measure(cycle, "guide-unloaded", options.samples)
            report(cycle=cycle, stage="restore", view_created_ms=open_tab("Guide", 3))
            measure(cycle, "guide-restored", options.samples)

            # A blank reader has no selected page. Panel commands must not
            # implicitly select a page, dismiss the panel or reopen it on Escape.
            x("mousemove", "--window", window, "350", "84", "click", "1", "key", "ctrl+t")
            check_window(process, "New tab", 3)
            x("key", "ctrl+h")
            check_window(process, "Library", 3)
            x("key", "Escape")
            check_window(process, "New tab", 3)
            x("mousemove", "--window", window, "950", "84", "click", "1")
            check_window(process, "Resources", 3)
            x("key", "alt+u")
            check_window(process, "Resources", 2, 1)
            x("key", "Escape")
            check_window(process, "New tab", 2, 1)
            report(cycle=cycle, stage="blank-tab-panels")
        process.stdin.write(b"close\n")
        process.stdin.flush()
        if process.wait(timeout=10):
            raise RuntimeError(f"Browser exited with {process.returncode}")
    finally:
        process.stdout.close()
        process.stdin.close()
        if process.poll() is None:
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
    check_exit(cycle, options.after if cycle == options.cycles or options.each else [1])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("--project", action="store_true", help="Use a Linux project-preview build and two local sign-ins")
    parser.add_argument("--cycles", type=int, default=1)
    parser.add_argument("--samples", type=int, default=1, help="One-second CPU samples per stage")
    parser.add_argument("--after", nargs="+", type=int, default=[5, 30, 60], help="Seconds after final exit")
    parser.add_argument("--each", action="store_true", help="Use full cooldown after every cycle")
    args = parser.parse_args()
    args.executable = args.executable.resolve(strict=True)
    if args.cycles < 1 or args.samples < 1 or args.after != sorted(set(args.after)) or args.after[0] < 1:
        parser.error("Use positive counts and increasing cooldown times.")
    if platform.system() != "Linux" or not shutil.which("xdotool") or not os.environ.get("DISPLAY"):
        parser.error("Run under isolated Linux X11 with xdotool installed.")
    if os.environ.get("WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS"):
        parser.error("WebKit sandboxing must be enabled.")
    # PR_SET_CHILD_SUBREAPER affects only this process and its own children.
    if ctypes.CDLL(None).prctl(36, 1, 0, 0, 0):
        parser.error("Cannot track adopted helper processes.")
    report(stage="configuration", kernel=platform.release(), machine=platform.machine(),
           executable_bytes=args.executable.stat().st_size, cycles=args.cycles, project=args.project,
           samples=args.samples, after=args.after, each=args.each)
    for cycle in range(1, args.cycles + 1):
        try:
            run(args, cycle)
        except (OSError, RuntimeError, subprocess.TimeoutExpired) as error:
            report(cycle=cycle, stage="failed", reason=str(error))
            raise SystemExit(1) from error


if __name__ == "__main__":
    main()
