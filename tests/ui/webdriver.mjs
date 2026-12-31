/** Drives a packaged QuireHut on Linux, on a screen, a message bus and a home folder of its own. */
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, readFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { join } from 'node:path';

const wait = (ms) => new Promise((ok) => setTimeout(ok, ms));
const freePort = () =>
  new Promise((ok, no) => {
    const server = createServer();
    server.once('error', no);
    server.listen(0, '127.0.0.1', () => {
      const { port } = server.address();
      server.close(() => ok(port));
    });
  });

/** Only what a program needs. Tokens of the person who runs this never reach a downloaded program. */
export function isolated(at) {
  const home = join(at, 'home');
  const env = { PATH: process.env.PATH, LANG: 'C.UTF-8', TZ: 'UTC', HOME: home };
  for (const name of ['config', 'cache', 'data', 'state', 'runtime']) {
    const folder = join(at, name);
    mkdirSync(folder, { recursive: true, mode: 0o700 });
    env[name === 'runtime' ? 'XDG_RUNTIME_DIR' : `XDG_${name.toUpperCase()}_HOME`] = folder;
  }
  mkdirSync(home, { recursive: true });
  return env;
}

const readProc = (id, what) => {
  try {
    return readFileSync(`/proc/${id}/${what}`, 'utf8');
  } catch {
    return '';
  }
};
const commandOf = (id) => readProc(id, 'cmdline');

export function findDriver(named) {
  if (named) return named;
  try {
    return execFileSync('which', ['WebKitWebDriver'], { encoding: 'utf8' }).trim();
  } catch {
    throw new Error('WebKitWebDriver is missing. Install webkitgtk-webdriver, or name the program with --driver.');
  }
}

export async function startPackaged(program, at, { driver, files = [] } = {}) {
  const port = await freePort();
  const env = { ...isolated(at), TAURI_WEBVIEW_AUTOMATION: 'true' };
  const inside = 'echo "$DISPLAY $XAUTHORITY"; exec dbus-run-session -- "$@" >/dev/null 2>&1';
  const child = spawn('xvfb-run', ['-a', 'sh', '-c', inside, 'sh', driver, `--port=${port}`], {
    env,
    cwd: env.HOME,
    detached: true,
    stdio: ['ignore', 'pipe', 'ignore'],
  });
  const display = new Promise((ok) => child.stdout.once('data', (line) => ok(String(line).trim().split(' '))));
  let ended;
  child.once('error', (e) => (ended = e.message));
  child.once('exit', (code, signal) => (ended = `${code ?? signal}`));
  const end = async () => {
    try {
      process.kill(-child.pid, 'SIGTERM');
    } catch {
      return;
    }
    for (let i = 0; i < 50 && ended === undefined; i++) await wait(100);
  };
  const ask = async (method, path, body) => {
    const reply = await fetch(`http://127.0.0.1:${port}${path}`, {
      method,
      headers: { 'Content-Type': 'application/json' },
      body: body && JSON.stringify(body),
      signal: AbortSignal.timeout(60000),
    });
    const { value } = await reply.json();
    if (!reply.ok) throw new Error(`WebDriver: ${value?.error ?? reply.status} ${value?.message ?? ''}`.trim());
    return value;
  };
  let session, made;
  try {
    for (let i = 0; ; i++) {
      assert.equal(ended, undefined, `The driver ended (${ended})`);
      try {
        await ask('GET', '/status');
        break;
      } catch (e) {
        if (i >= 50) throw e;
        await wait(200);
      }
    }
    const options = { binary: program, args: files };
    const answer = await ask('POST', '/session', { capabilities: { alwaysMatch: { 'webkitgtk:browserOptions': options } } });
    session = `/session/${answer.sessionId}`;
    made = answer.capabilities;
  } catch (e) {
    await end();
    throw e;
  }
  /** Runs a function in the page. Its last argument answers. */
  const page = (what, ...args) => ask('POST', `${session}/execute/async`, { script: `(${what})(...arguments)`, args });
  const invoke = (name, args = {}) =>
    page(
      (name, args, done) =>
        window.__TAURI_INTERNALS__.invoke(name, args).then(
          (value) => done({ value: value ?? null }),
          (refused) => done({ refused }),
        ),
      name,
      args,
    );
  const until = async (what, why, ...args) => {
    for (let i = 0; i < 60; i++) {
      const found = await page(what, ...args);
      if (found) return found;
      await wait(250);
    }
    throw new Error(`Not reached: ${why}`);
  };
  await until((done) => done(!!document.querySelector('h1')), 'the first screen');
  const [DISPLAY, XAUTHORITY] = await display;
  const tool = (...args) =>
    execFileSync('xdotool', args, { env: { ...env, DISPLAY, XAUTHORITY }, encoding: 'utf8', stdio: 'pipe' }).trim();
  // No window manager gives a window the keyboard here.
  const focus = (name) => tool('windowfocus', '--sync', tool('search', '--onlyvisible', '--name', name).split('\n').at(-1));
  const processId = made['webkit:processID'];
  /** Other copies of the program can run on this computer, so only what this one started counts. */
  const startedBy = (id) => {
    for (let at = Number(id); at > 1; at = Number(readProc(at, 'status').match(/^PPid:\s+(\d+)/m)?.[1] ?? 0))
      if (at === processId) return true;
    return false;
  };
  return {
    kind: 'packaged',
    call: (command) => invoke('call', { command }),
    /** Opens a screen by its name, as a person does with the command palette, and one of the tools in it. */
    async screen(name, inside) {
      await page((done) => {
        document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', code: 'KeyK', ctrlKey: true, bubbles: true }));
        done(null);
      });
      await until((done) => done(!!document.querySelector('[aria-controls="palette-list"]')), 'the command palette');
      await page((name, done) => {
        const box = document.querySelector('[aria-controls="palette-list"]');
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(box, name);
        box.dispatchEvent(new Event('input', { bubbles: true }));
        done(null);
      }, name);
      await until(
        (name, done) => {
          const row = [...document.querySelectorAll('#palette-list [role=option]')].find(
            (r) => r.querySelector('strong')?.textContent.trim() === name,
          );
          row?.click();
          done(!!row);
        },
        `${name} in the command palette`,
        name,
      );
      if (inside)
        await until(
          (name, done) => {
            const card = [...document.querySelectorAll('main button, main a')].find((b) => b.innerText.trim().startsWith(name));
            card?.click();
            done(!!card);
          },
          `${inside} in ${name}`,
          inside,
        );
      await wait(2500);
      return page((done) => done(document.body.innerText));
    },
    /** Quits with the keys a person uses, so the page can keep its work first. */
    async stop() {
      focus('^QuireHut$');
      tool('key', 'ctrl+q');
      let open = true;
      for (let i = 0; i < 60 && open; i++) {
        await wait(250);
        open = existsSync(`/proc/${processId}`) && !/^State:\s+Z/m.test(readFileSync(`/proc/${processId}/status`, 'utf8'));
      }
      const asked =
        open && (await page((done) => done(document.querySelector('[role=dialog]')?.innerText ?? '')).catch(() => ''));
      await end();
      assert.ok(!open, `The program did not close. ${asked}`);
    },
    /** Answers the dialog of the system that a command opens, by typing the place into it. */
    async choose(command, path) {
      const before = tool('search', '--onlyvisible', '--name', '.').split('\n');
      const answer = invoke('call', { command });
      let dialog;
      for (let i = 0; i < 40 && !dialog; i++) {
        await wait(250);
        dialog = tool('search', '--onlyvisible', '--name', '.')
          .split('\n')
          .find((w) => !before.includes(w));
      }
      assert.ok(dialog, 'No dialog of the system appeared');
      tool('windowfocus', '--sync', dialog);
      await wait(500);
      // A dialog that saves offers a name, and marks only the part before its ending.
      if (command.do === 'pickSave') tool('key', 'ctrl+a');
      // The first stroke opens the line for a path, which misses keys until it is there.
      tool('type', '/');
      await wait(500);
      tool('type', '--delay', '20', path.slice(1));
      await wait(500);
      tool('key', 'Return');
      const { value, refused } = await answer;
      assert.equal(refused, undefined, `${command.do} was refused`);
      return value;
    },
    killWorkers() {
      const workers = readdirSync('/proc').filter(
        (id) => /^\d+$/.test(id) && startedBy(id) && commandOf(id).includes('quirehut-worker'),
      );
      for (const id of workers) process.kill(Number(id), 'SIGKILL');
      return workers.length;
    },
    killProgram: () => process.kill(processId, 'SIGKILL'),
    kill: end,
  };
}
