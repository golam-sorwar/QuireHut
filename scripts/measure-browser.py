"""Measure the standalone offline helper on an isolated Linux X11 display.

Run with xdotool on PATH and 100% scaling. The default opens the normal
toolbar and tests lazy tabs without making requests. --project checks two
synthetic roles against a local server. Add --reset-session to exercise the
trusted session reset controls. --draft verifies native leave warnings on a
local project. --fixtures requires browser-fixtures. --links takes the
JSON lines log of a running browser-fixture.py --https in a disposable
network namespace. Use the isolated setup in that script at 100% scale.
Transition times include X11 input delivery and native window-title observation.
Neither the readiness handshake nor a title change measures time to first paint.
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
from tempfile import TemporaryDirectory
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
            scale = 100 / os.sysconf("SC_CLK_TCK") / (end - start)
            cpu.append({p: scale * (after[p][1] - before[p][1]) for p in after})
            if len(cpu) == samples:
                break
        else:
            cpu.clear()
        before, start = after, end
    else:
        raise RuntimeError(f"No stable process tree for {stage}")
    processes = [{"pid": key[0], "name": name, "pss_kib": pss(key[0]),
                  "cpu_percent_one_core": [round(row[key], 3) for row in cpu]}
                 for key, (name, _) in after.items()]
    if tree().keys() != after.keys():
        raise RuntimeError(f"Process tree changed while measuring {stage}")
    sizes = [item["pss_kib"] for item in processes]
    report(cycle=cycle, stage=stage, processes=processes,
           cpu_percent_one_core=[round(sum(row.values()), 3) for row in cpu],
           total_pss_kib=None if None in sizes else sum(sizes))
    if None in sizes:
        raise RuntimeError("Incomplete PSS. Check access to /proc/*/smaps_rollup.")


def x(*args, search=False):
    result = subprocess.run(["xdotool", *args], stdout=subprocess.PIPE, timeout=4)
    if result.returncode and not (search and result.returncode == 1):
        raise RuntimeError(f"xdotool {args[0]} failed")
    return result.stdout.decode(errors="replace").strip()


def check_window(process, page, count, unloaded=0):
    title = f"QuireHut Browser · {page} · {count} loaded · {unloaded} unloaded"
    deadline = monotonic() + 10
    while monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError(f"Browser exited with {process.returncode}")
        window = x("search", "--onlyvisible", "--all", "--pid", str(process.pid),
                   "--name", f"^{title}$", search=True)
        if window.isdigit():
            return window
        sleep(0.02)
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


def production_check(process, window, cycle, samples):
    """Prove the toolbar handles input, including a return to the correct neighbour."""
    def transition(key, page):
        begin = monotonic()
        x("key", key)
        check_window(process, page, 0)
        return round((monotonic() - begin) * 1000)

    transition("ctrl+h", "Library")
    transition("Escape", "New tab")
    opened = transition("ctrl+shift+p", "Private tab")
    regular = transition("ctrl+1", "New tab")
    private = transition("ctrl+2", "Private tab")
    report(cycle=cycle, stage="switch", open_private_ms=opened,
           to_regular_ms=regular, to_private_ms=private)
    measure(cycle, "two-blank-tabs", samples)
    transition("ctrl+t", "New tab")
    recovered = transition("ctrl+w", "Private tab")
    transition("ctrl+w", "New tab")
    x("mousemove", "--window", window, "950", "84", "click", "1")
    check_window(process, "Resources", 0)
    transition("Escape", "New tab")
    report(cycle=cycle, stage="return-to-neighbour", recovered_ms=recovered)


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
            x("key", "Tab", "Return")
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
                click(350, 84)
                x("key", "ctrl+a")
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

    def approve():
        x("key", "Tab")
        sleep(0.2)
        x("key", "Return")

    def visit(private):
        click(350, 84)
        x("key", "ctrl+a")
        x("type", "--delay", "12", address)
        x("key", "Return")
        expect("Private tab" if private else "New tab", 2 if private else 0)
        unchanged()
        approve()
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
    approve()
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
    approve()
    expect("Website", 4)
    role("Guest", opened=True)
    unchanged()
    report(cycle=cycle, stage="link-review", retained="Admin", fresh="Guest", private_fresh="Guest")


def run(options, cycle, home):
    # Match the native launch boundary. Keep loader paths for an extracted
    # test runtime, without inheriting account or credential variables.
    keys = ("HOME", "LANG", "LC_ALL", "DISPLAY", "XAUTHORITY", "XDG_RUNTIME_DIR",
            "DBUS_SESSION_BUS_ADDRESS", "XDG_DATA_DIRS", "WEBKIT_DISABLE_DMABUF_RENDERER",
            "LD_LIBRARY_PATH", "WEBKIT_EXEC_PATH", "GIO_MODULE_DIR", "GSETTINGS_SCHEMA_DIR")
    env = {key: os.environ[key] for key in keys if key in os.environ}
    env["PATH"] = "/usr/bin:/bin"
    env["HOME"] = home
    env["QUIREHUT_BROWSER_HOME"] = str(Path(home, "browser"))
    start = monotonic()
    process = subprocess.Popen([options.executable, "--offline-browser"], stdin=subprocess.PIPE,
                               stdout=subprocess.PIPE, env=env)
    try:
        process.stdin.write(b"quirehut-browser-v1\n")
        process.stdin.flush()
        if not select.select([process.stdout], [], [], 12)[0] or os.read(process.stdout.fileno(), 6) != b"ready\n":
            raise RuntimeError("The Browser helper failed the startup handshake")
        ready = monotonic()
        window = check_window(process, "New tab", 0)
        report(cycle=cycle, stage="controls", startup_ms=round((ready - start) * 1000),
               visible_title_ms=round((monotonic() - start) * 1000))
        x("windowfocus", "--sync", window)
        measure(cycle, "blank", options.samples)

        if options.links:
            link_check(process, window, cycle, options.links)
            measure(cycle, "four-web-sessions", options.samples)
        elif options.project or options.draft:
            project_check(process, window, cycle, options.reset_session, options.draft)
            measure(cycle, "after-draft" if options.draft else "two-project-sessions", options.samples)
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
        else:
            production_check(process, window, cycle, options.samples)
        close = monotonic()
        process.stdin.write(b"close\n")
        process.stdin.flush()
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
    check_exit(cycle, options.after if cycle == options.cycles or options.each else [1])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--project", action="store_true", help="Use a Linux project-preview build and two local sign-ins")
    mode.add_argument("--links", type=Path, help="Read the isolated HTTPS fixture log during native link tests")
    mode.add_argument("--draft", action="store_true", help="Test a local draft in the Linux project preview")
    mode.add_argument("--fixtures", action="store_true", help="Exercise the browser-fixtures build's practice tabs")
    parser.add_argument("--reset-session", action="store_true", help="Test cancellation and reset in --project")
    parser.add_argument("--cycles", type=int, default=1)
    parser.add_argument("--samples", type=int, default=1, help="One-second CPU samples per stage")
    parser.add_argument("--after", nargs="+", type=int, default=[5, 30, 60], help="Seconds after final exit")
    parser.add_argument("--each", action="store_true", help="Use full cooldown after every cycle")
    args = parser.parse_args()
    if args.reset_session and not args.project:
        parser.error("--reset-session needs --project")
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
           fixtures=args.fixtures, draft=args.draft, links=bool(args.links), reset=args.reset_session,
           samples=args.samples, after=args.after, each=args.each)
    with TemporaryDirectory(prefix="qh-benchmark-") as home:
        for cycle in range(1, args.cycles + 1):
            try:
                run(args, cycle, home)
            except (OSError, RuntimeError, subprocess.TimeoutExpired) as error:
                report(cycle=cycle, stage="failed", reason=str(error))
                raise SystemExit(1) from error


if __name__ == "__main__":
    main()
