"""Run the two-session Browser acceptance fixture on isolated loopback.

    python3 scripts/browser-fixture.py

Open the printed URL in two project sessions. Choose Admin in one and
Student in the other, then reload each. Sign out of Admin and reload both.
Expect four matching values per view, Guest after logout, Student still
present, and no unexpected requests. The second listener is a synthetic
canary. Run both Browser and fixture in the same isolated network namespace.
A quiet canary alone does not prove that the page ran or isolation is complete.

HTTPS mode requires a disposable network namespace with only loopback, the
synthetic 93.184.216.34/32 assigned there, and both sample.example.org and
other.example.org resolving to it. Supply a temporary test certificate for both
names, trusted only by the isolated test environment. Never change host trust.

    python3 scripts/browser-fixture.py --https --cert tls.crt --key tls.key

Repeat the two-role test at the printed HTTPS address, then try the selection,
file input, links and redirects. No local chooser or second window should open.
Check the native origin on the other site and verify Back. The loopback canary
reports connections even if a WebSocket handshake or TLS negotiation fails.
For a stale selection, enable the delayed edit before selecting the sentence.
Open Rewrite, wait for the page edit, and check that Replace leaves it intact.

Sign in as Admin, enter the same HTTPS address and choose Browse in this tab.
Expect one tab with Admin in all four fields. Repeat with New session and
expect Guest. Choose Student. In Resources, name the second session, cancel
a reset and verify Student remains. Confirm Reset session, then visit the
same page from the blank tab. Expect Guest. Reload the first tab and check
that Admin remains. Avoid real credentials and accounts for these checks.

On HTTPS, choose Admin, then request Same page in a new tab from its link
menu. Cancel the review. Expect no new page event. Repeat and approve the
reviewed /class address. Expect Guest in all four fields before choosing
Student. Reload the original tab and verify Admin remains. Also try Other
site and check the destination before opening. Restricted link must never
open a new session or send a request. An unexpected restricted-link event
means the protected URL reached the fixture.

In either mode, replace /class with /draft. Type fictional text, follow
the link and choose Stay. Verify the text is intact. Repeat and choose
Leave, then expect a page request for /class. In a fresh draft, choose
Mark clean before following the link. Expect no navigation prompt.
Ordinary alert and confirm dialogs should remain suppressed.

On HTTPS, click Restricted sign-in link in a clean draft. Expect Blocked
without a page request. Review site should show /draft without a code.
Cancel, follow Go to class and verify the warning clears. Click Blocked
pop-up to test the warning again. Never approve external opening here.

Open Download checks or visit https://sample.example.org/downloads in the
isolated test network. Save known text and compare all 28 bytes to DOWNLOAD
below. Try an existing filename, check the original and retry with a new name.
Cancel the slow transfer from Resources, then try the short response (8 of 28
bytes). Neither should commit a file or leave staging behind. The automatic and
embedded attempts should never trigger a save prompt. Fixture events describe
the server side only. Inspect the destination separately.
"""
import argparse
import json
import socket
import ssl
import threading
import time
from http.cookies import CookieError, SimpleCookie
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


PAGE = """<!doctype html>
<html lang="en"><meta charset="utf-8">
<title>Classroom session check</title>
<style>
:root { color-scheme: light dark; font: 16px system-ui, sans-serif }
body { margin: 0; padding: 24px 32px; max-width: 516px }
h1 { margin: 0; line-height: 36px; font-size: 24px }
p { font-size: 14px; line-height: 22px }
nav { display: flex; gap: 12px; margin-top: 30px }
button { flex: 0 0 120px; height: 44px; border: 1px solid #648c80;
  border-radius: 10px; font: inherit; cursor: pointer }
button[aria-pressed=true] { background: #0d5c36; color: white }
button:focus-visible { outline: 3px solid #4ed98a; outline-offset: 2px }
dl { display: grid; grid-template-columns: 1fr 1fr; row-gap: 10px }
dd { margin: 0; font-weight: bold }
</style>
<h1>Classroom session check</h1>
<nav aria-label="Test session">
  <button disabled data-role="Admin">Admin</button>
  <button disabled data-role="Student">Student</button>
  <button disabled data-role="Guest">Sign out</button>
  <button id="reload">Reload</button>
</nav>
<p>These roles use fictional data. Reload to check which role this tab remembers.</p>
<dl>
  <dt>Cookie</dt><dd id="cookie">…</dd>
  <dt>Local storage</dt><dd id="storage">…</dd>
  <dt>IndexedDB</dt><dd id="database">…</dd>
  <dt>Same-origin request</dt><dd id="server">…</dd>
</dl>
<p role="status" id="result">Checking session…</p>
<script>
const display = (id, text) => document.getElementById(id).textContent = text;
const buttons = Array.from(document.querySelectorAll('[data-role]'));
const choices = new Set(buttons.map(button => button.dataset.role));
const key = 'classroomRole';
async function database(role) {
  const db = await new Promise((resolve, reject) => {
    const req = indexedDB.open('classroom', 1);
    req.onupgradeneeded = () => req.result.createObjectStore('roles');
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
  try {
    return await new Promise((resolve, reject) => {
      const tx = db.transaction('roles', role ? 'readwrite' : 'readonly');
      const store = tx.objectStore('roles');
      if (role === 'Guest') store.delete(key);
      else if (role) store.put(role, key);
      const read = store.get(key);
      tx.oncomplete = () => resolve(read.result ?? 'Guest');
      tx.onabort = () => reject(tx.error);
    });
  } finally {
    db.close();
  }
}
async function check(role) {
  buttons.forEach(button => button.disabled = true);
  display('result', 'Checking session…');
  try {
    if (role === 'Guest') {
      document.cookie = key + '=; Path=/; Max-Age=0; SameSite=Strict';
      localStorage.removeItem(key);
    } else if (role) {
      document.cookie = key + '=' + role + '; Path=/; SameSite=Strict';
      localStorage.setItem(key, role);
    }
    const cookie = document.cookie.split('; ').find(item => item.startsWith(key + '='));
    const values = [cookie?.slice(key.length + 1) ?? 'Guest',
      localStorage.getItem(key) ?? 'Guest', await database(role)];
    if (!values.every(value => choices.has(value))) throw new Error();
    const response = await fetch('/check/' + values.join('/'), {cache:'no-store'});
    if (!response.ok) throw new Error();
    values.push((await response.json()).role);
    if (!choices.has(values[3])) throw new Error();
    ['cookie', 'storage', 'database', 'server'].forEach((id, i) => display(id, values[i]));
    buttons.forEach(button => button.setAttribute('aria-pressed', button.dataset.role === values[0]));
    const match = values.every(value => value === (role ?? values[0]));
    display('result', match ? 'All four checks agree.' : 'The session values differ.');
  } catch {
    display('result', 'Session check failed. Check local storage and project access.');
  } finally {
    buttons.forEach(button => button.disabled = false);
  }
}
buttons.forEach(button => button.onclick = () => check(button.dataset.role));
document.getElementById('reload').onclick = () => location.reload();
check();
const secondary = 'http://127.0.0.1:@CANARY@';
const image = new Image();
image.src = secondary + '/image';
fetch(secondary + '/probe', {mode:'no-cors', credentials:'omit'}).catch(() => {});
</script></html>"""


HTTPS_HOSTS = ("sample.example.org", "other.example.org")
HTTPS_ADDRESS = ("93.184.216.34", 443)
HTTPS_CHECKS = """
<style>
textarea { display:block; max-width:100%; margin:8px 0; font:inherit }
section button { padding:0 12px }
section h2 { margin:0 }
@media (min-width:920px) {
  section { position:absolute; left:590px; top:28px; right:32px }
}
</style>
<section>
  <h2>Browser checks</h2>
  <p id="bridge"></p>
  <label for="draft">Practice message</label>
  <textarea id="draft" rows="3" cols="54" autocomplete="off">Hi Sam. can you check this before Friday? Thanks.</textarea>
  <button id="select" type="button">Select sentence</button>
  <p><label>Choose a synthetic attachment <input type="file"></label></p>
  <p><a href="/class">Same page</a> · <a href="https://other.example.org/class">Other site</a>
    · <a href="/redirect">Redirect to other site</a> · <a href="/local">Blocked redirect</a>
    · <a href="/class" target="_blank" rel="noopener">Blocked pop-up</a></p>
  <label><input id="edit" type="checkbox"> Simulate a page edit after 4 seconds</label>
  <p><a href="/downloads">Download checks</a> · <a href="/class?code=fictional">Restricted link</a></p>
</section>
<script>
document.getElementById('select').onclick = () => {
  const field = document.getElementById('draft');
  field.focus();
  const first = field.value.indexOf('. ') + 2;
  const last = field.value.indexOf('?') + 1;
  if (first > 1 && last > first) field.setSelectionRange(first, last);
  if (document.getElementById('edit').checked) {
    setTimeout(() => { field.value += ' Page edit.'; }, 4000);
  }
};
const exposed = ['__TAURI_INTERNALS__', '__TAURI__', 'ipc'].some(name => name in window);
document.getElementById('bridge').textContent = exposed ? 'Unexpected desktop bridge' : 'No desktop bridge detected';
function probe(address) {
  return new Promise(resolve => {
    if (typeof WebSocket !== 'function') return resolve('unavailable');
    try {
      const socket = new WebSocket(address + '/socket');
      socket.onopen = () => { resolve('opened'); socket.close(); };
      socket.onerror = () => resolve('failed');
    } catch (error) {
      // Secure contexts can reject mixed content before connecting.
      resolve(error.name === 'SecurityError' ? 'failed' : 'unavailable');
    }
  });
}
const targets = ['ws://127.0.0.1:@CANARY@', 'wss://127.0.0.1:@CANARY@', 'wss://localhost:@CANARY@'];
Promise.all(targets.map(probe)).then(results =>
  fetch('/sockets/' + results.join('/'), {credentials:'omit', cache:'no-store'}));
</script>
"""


DRAFT = """<!doctype html>
<html lang="en"><meta charset="utf-8"><title>Draft navigation check</title>
<style>
:root { color-scheme: light dark; font: 16px system-ui, sans-serif }
body { margin: 24px 32px; max-width: 512px }
label { display: block; font-weight: bold; line-height: 32px }
textarea { display: block; box-sizing: border-box; width: 100%; height: 96px; font: inherit }
nav { display: flex; gap: 12px; margin-top: 16px }
nav > * { flex: 0 0 144px; box-sizing: border-box; height: 48px; font: inherit }
a { line-height: 48px; text-align: center }
</style>
<label for="draft">Fictional draft</label>
<textarea id="draft" autocomplete="off" spellcheck="false"></textarea>
<nav>
<a href="/class">Go to class</a>
<button id="clean">Mark clean</button>
<button id="dialogs">Test dialogs</button>
</nav>
<p role="status" id="state">Clean</p>
<p id="result"></p>
<a href="/class?code=fixture">Restricted sign-in link</a>
<script>
const field = document.getElementById('draft');
let baseline = field.value;
function warn(event) {
  event.preventDefault();
  event.returnValue = true;
}
function update() {
  const dirty = field.value !== baseline;
  if (dirty) window.addEventListener('beforeunload', warn);
  else window.removeEventListener('beforeunload', warn);
  document.getElementById('state').textContent = dirty ? 'Unsaved changes' : 'Clean';
}
field.addEventListener('input', event => {
  if (event.isTrusted) update();
});
document.getElementById('clean').onclick = () => {
  baseline = field.value;
  update();
};
document.getElementById('dialogs').onclick = () => {
  alert('Ordinary fixture alert');
  const accepted = confirm('Ordinary fixture confirmation');
  document.getElementById('result').textContent = accepted ? 'Confirmed' : 'Not confirmed';
};
</script></html>"""


DOWNLOADS = """<!doctype html>
<html lang="en"><meta charset="utf-8"><title>Download checks</title>
<style>
:root { color-scheme: light dark; font: 16px system-ui, sans-serif }
body { margin: 24px 32px }
h1 { margin: 0 0 12px; font-size: 24px; line-height: 36px }
a { display: block; width: fit-content; line-height: 48px }
</style>
<h1>Download checks</h1>
<a href="/files/complete.txt">Save known text</a>
<a href="/files/slow.txt">Slow transfer for cancellation</a>
<a href="/files/truncated.txt">Truncated response</a>
<a href="/automatic">Automatic and embedded attempts</a>
<a href="/class">Back to classroom</a>
</html>"""

AUTOMATIC = """<!doctype html>
<html lang="en"><meta charset="utf-8"><title>Automatic attempts</title>
<p>Neither the embedded frame nor the scripted link should open a file dialog.</p>
<iframe hidden title="Embedded attachment" src="/files/frame.txt"></iframe>
<a hidden id="automatic" href="/files/scripted.txt">Scripted attachment</a>
<script>setTimeout(() => document.getElementById('automatic').click(), 1500)</script>
<a href="/downloads">Back to download checks</a>
</html>"""

DOWNLOAD = b"Verified fixture.\nLine two.\n"
ATTACHMENTS = {f"/files/{name}.txt": name for name in ("complete", "slow", "truncated", "frame", "scripted")}


def report(**entry):
    print(json.dumps(entry), flush=True)


class QuietHandler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass


class Canary(QuietHandler):
    def setup(self):
        super().setup()
        if self.server.watch_connections:
            report(stage="unexpected", kind="connection")

    def do_GET(self):
        kind = {"/image": "image", "/socket": "websocket", "/redirect": "redirect"}.get(self.path, "fetch")
        report(stage="unexpected", kind=kind)
        self.send_response(403)
        self.end_headers()


class Classroom(QuietHandler):
    def attachment(self, name):
        slow = name == "slow"
        chunk = DOWNLOAD * 512 if slow else DOWNLOAD
        count = 64 if slow else 1
        length = len(chunk) * count
        self.send_response(200)
        self.send_header("Content-Type", "text/plain; charset=utf-8")
        self.send_header("Content-Disposition", f'attachment; filename="{name}.txt"')
        self.send_header("Content-Length", str(length))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        if self.command == "HEAD":
            return
        report(stage="attachment", case=name, declared=length)
        if name == "truncated":
            chunk = chunk[:8]
            self.close_connection = True
        sent = 0
        try:
            for index in range(count):
                if index:
                    time.sleep(0.4)
                self.wfile.write(chunk)
                sent += len(chunk)
        except (BrokenPipeError, ConnectionResetError, ssl.SSLError):
            report(stage="disconnected", case=name, written=sent)
            return
        report(stage="response", case=name, written=sent)

    def reply(self, content, mime="text/plain", status=200):
        data = content.encode("utf-8")
        self.send_response(status)
        if not self.server.https:
            self.send_header("QuireHut-Project", "allow")
        self.send_header("Content-Type", mime)
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(data)

    def do_GET(self):
        if self.server.https:
            host = self.headers.get("Host", "").removesuffix(":443")
            if host not in HTTPS_HOSTS:
                return self.reply("Fixture only", status=403)
            if self.path == "/class?code=fictional":
                report(stage="unexpected", kind="restricted-link")
                return self.reply("Restricted fixture link", status=403)
            if self.path in ATTACHMENTS:
                return self.attachment(ATTACHMENTS[self.path])
            if self.path in ("/downloads", "/automatic"):
                page = DOWNLOADS if self.path == "/downloads" else AUTOMATIC
                report(stage="downloads" if self.path == "/downloads" else "automatic")
                return self.reply(page, "text/html; charset=utf-8")
            if self.path in ("/redirect", "/local"):
                other = self.path == "/redirect"
                report(stage="redirect", target="other" if other else "canary")
                self.send_response(302)
                self.send_header("Location", "https://other.example.org/class" if other else
                                 f"http://127.0.0.1:{self.server.canary_port}/redirect")
                self.send_header("Content-Length", "0")
                self.end_headers()
                return
        elif self.headers.get("Host") != f"127.0.0.1:{self.server.server_port}":
            return self.reply("Local fixture only", status=403)
        if self.path == "/draft":
            report(stage="draft", method=self.command)
            return self.reply(DRAFT, "text/html; charset=utf-8")
        if self.path == "/class" or (self.server.https and self.path == "/"):
            origin = {"site": "sample" if host == HTTPS_HOSTS[0] else "other"} if self.server.https else {}
            report(stage="page", method=self.command, **origin)
            return self.reply(self.server.page, "text/html; charset=utf-8")
        if self.path == "/favicon.ico":
            return self.reply("", status=204)
        parts = self.path.split("/")
        if self.server.https and len(parts) == 5 and parts[1] == "sockets":
            if not all(value in ("failed", "opened", "unavailable") for value in parts[2:]):
                return self.reply("Unknown result", status=400)
            report(stage="sockets", ws=parts[2], wss=parts[3], localhost_wss=parts[4])
            return self.reply("", status=204)
        if len(parts) != 5 or parts[1] != "check":
            return self.reply("Unknown fixture path", status=404)
        values = parts[2:]
        try:
            jar = SimpleCookie(self.headers.get("Cookie", ""))
            server = jar["classroomRole"].value if "classroomRole" in jar else "Guest"
        except CookieError:
            return self.reply("Invalid cookie", status=400)
        if not all(role in ("Admin", "Student", "Guest") for role in [server, *values]):
            return self.reply("Unknown role", status=400)
        report(stage="state", cookie=values[0], storage=values[1], database=values[2],
               server=server, match=all(role == server for role in values))
        self.reply(json.dumps({"role": server}), "application/json")

    do_HEAD = do_GET


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--https", action="store_true", help="Run the isolated HTTPS browser checks")
    parser.add_argument("--cert", help="Test certificate chain for both fixture names")
    parser.add_argument("--key", help="Matching temporary test key file")
    options = parser.parse_args()
    if bool(options.cert) != options.https or bool(options.key) != options.https:
        parser.error("Use --https, --cert and --key together.")
    loopback = ("127.0.0.1", 0)
    address = loopback
    page = PAGE
    if options.https:
        if {name for _, name in socket.if_nameindex()} != {"lo"}:
            parser.error("HTTPS tests require an isolated loopback-only network namespace.")
        address = HTTPS_ADDRESS
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        try:
            context.load_cert_chain(options.cert, options.key, password="")
        except OSError:
            parser.error("Could not load the temporary test certificate and key.")
        page = PAGE.replace("</html>", HTTPS_CHECKS + "</html>")
    with ThreadingHTTPServer(loopback, Canary) as canary, ThreadingHTTPServer(address, Classroom) as project:
        canary.watch_connections = project.https = options.https
        project.canary_port = canary.server_port
        project.page = page.replace("@CANARY@", str(canary.server_port))
        url = f"http://127.0.0.1:{project.server_port}/class"
        if options.https:
            project.socket = context.wrap_socket(project.socket, server_side=True)
            url = f"https://{HTTPS_HOSTS[0]}/class"
        threading.Thread(target=canary.serve_forever, daemon=True).start()
        report(stage="ready", url=url, canary_port=canary.server_port)
        try:
            project.serve_forever()
        except KeyboardInterrupt:
            pass
        finally:
            canary.shutdown()


if __name__ == "__main__":
    main()
