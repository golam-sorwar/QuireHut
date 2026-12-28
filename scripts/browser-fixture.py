"""Run the two-session Browser acceptance fixture on isolated loopback.

    python3 scripts/browser-fixture.py

Open the printed URL in two project sessions. Choose Admin in one and
Student in the other, then reload each. Sign out of Admin and reload both.
Expect four matching values per view, Guest after logout, Student still
present, and no unexpected requests. The second listener is a synthetic
canary. Run both Browser and fixture in the same isolated network namespace.
A quiet canary alone does not prove that the page ran or isolation is complete.
"""
import json
import threading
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


def report(**entry):
    print(json.dumps(entry), flush=True)


class QuietHandler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass


class Canary(QuietHandler):
    def do_GET(self):
        report(stage="unexpected", kind="image" if self.path == "/image" else "fetch")
        self.send_response(403)
        self.end_headers()


class Classroom(QuietHandler):
    def reply(self, content, mime="text/plain", status=200):
        data = content.encode("utf-8")
        self.send_response(status)
        self.send_header("QuireHut-Project", "allow")
        self.send_header("Content-Type", mime)
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(data)

    def do_GET(self):
        if self.headers.get("Host") != f"127.0.0.1:{self.server.server_port}":
            return self.reply("Local fixture only", status=403)
        if self.path == "/class":
            report(stage="page", method=self.command)
            return self.reply(self.server.page, "text/html; charset=utf-8")
        if self.path == "/favicon.ico":
            return self.reply("", status=204)
        parts = self.path.split("/")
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
    loopback = ("127.0.0.1", 0)
    with ThreadingHTTPServer(loopback, Canary) as canary, ThreadingHTTPServer(loopback, Classroom) as project:
        project.page = PAGE.replace("@CANARY@", str(canary.server_port))
        threading.Thread(target=canary.serve_forever, daemon=True).start()
        report(stage="ready", url=f"http://127.0.0.1:{project.server_port}/class", canary_port=canary.server_port)
        try:
            project.serve_forever()
        except KeyboardInterrupt:
            pass
        finally:
            canary.shutdown()


if __name__ == "__main__":
    main()
