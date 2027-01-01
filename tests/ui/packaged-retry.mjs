#!/usr/bin/env node
/**
 * Failure and retry in a packaged QuireHut on Linux, with its real window, worker and system dialog:
 *
 *   node tests/ui/packaged-retry.mjs <QuireHut-linux-x64.deb or program> [--driver WebKitWebDriver]
 *
 * Nothing is installed. The profile and all files are made up and live in a temporary folder.
 * It needs xvfb-run, dbus-run-session, xdotool and WebKitWebDriver (package webkitgtk-webdriver).
 */
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { chmodSync, copyFileSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { parseArgs } from 'node:util';
import { failAndRetry } from '../fixtures/retry.mjs';
import { findDriver, startPackaged } from './webdriver.mjs';

const { values, positionals } = parseArgs({ allowPositionals: true, options: { driver: { type: 'string' } } });
assert.equal(positionals.length, 1, 'Name one package or program');
assert.notEqual(process.getuid?.(), 0, 'A folder that may not be written needs an ordinary account');
const root = resolve(import.meta.dirname, '../..');
const driver = findDriver(values.driver && resolve(values.driver));
const work = realpathSync(mkdtempSync(join(tmpdir(), 'quirehut-retry-')));
const wait = (ms) => new Promise((ok) => setTimeout(ok, ms));
let app;
let failed = true;
try {
  let program = resolve(positionals[0]);
  if (program.endsWith('.deb')) {
    mkdirSync(join(work, 'app'));
    execFileSync('dpkg-deb', ['-x', program, join(work, 'app')]);
    program = join(work, 'app/usr/bin/QuireHut');
  }
  const cli = join(program, '../quirehut-cli');
  console.log(execFileSync(cli, ['--version'], { encoding: 'utf8' }).trim());
  failAndRetry(cli, join(root, 'crates/pdf/tests/made/browser.pdf'), join(work, 'command line'));

  const profile = join(work, 'profile');
  const inputs = join(profile, 'home');
  const out = join(inputs, 'Results');
  mkdirSync(out, { recursive: true });
  const names = ['report', 'columns', 'browser'];
  const files = names.map((name) => join(inputs, `${name}.pdf`));
  names.forEach((name, i) => copyFileSync(join(root, `crates/pdf/tests/made/${name}.pdf`), files[i]));
  const originals = files.map((f) => readFileSync(f));
  const start = async (...opened) => {
    app = await startPackaged(program, profile, { driver, files: opened });
    const run = async (command) => {
      const { value, refused } = await app.call(command);
      if (refused) throw new Error(`${command.do} was refused: ${JSON.stringify(refused)}`);
      return value;
    };
    const until = async (what, why) => {
      for (let i = 0; i < 120; i++) {
        const found = await what();
        if (found) return found;
        await wait(250);
      }
      throw new Error(`Not reached: ${why}`);
    };
    return { run, until };
  };

  // 1. The folder cannot be written. Every file fails with a reason, and the retry saves each one once.
  const { run, until } = await start(...files);
  const handles = await until(async () => {
    const list = (await run({ do: 'history' })).filter((h) => h.file);
    return list.length === 3 && names.map((n) => list.find((h) => h.name === `${n}.pdf`).file.handle);
  }, 'three open files');
  const grant = await app.choose({ do: 'pickFolder' }, out);
  assert.equal(grant?.name, 'Results', 'The folder was not chosen in the dialog of the system');
  const request = {
    schema: 1,
    inputs: handles.map((handle) => ({ handle, revision: '' })),
    steps: [{ op: 'rotate-pages', pages: 'all', degrees: 90 }],
    pattern: '{stem}-turned.{ext}',
    destination: { grant: grant.grant, conflict: 'number' },
  };
  const ended = (job) =>
    until(async () => {
      const now = await run({ do: 'snapshot', job });
      return ['completed', 'failed', 'cancelled'].includes(now.state) && now;
    }, 'the end of the job');
  chmodSync(out, 0o500);
  const job = await run({ do: 'start', request });
  const first = await ended(job);
  assert.deepEqual(
    first.items.map((i) => i.state),
    ['failed', 'failed', 'failed'],
  );
  assert.ok(
    first.items.every((i) => i.error?.code),
    'A failed file has no reason',
  );
  chmodSync(out, 0o700);
  assert.deepEqual(readdirSync(out), [], 'A failed save left something behind');
  const again = (await run({ do: 'retryFailed', job })) ?? job;
  const second = await ended(typeof again === 'string' ? again : job);
  assert.deepEqual(
    second.items.map((i) => i.state),
    ['completed', 'completed', 'completed'],
  );
  assert.deepEqual(readdirSync(out).sort(), names.map((n) => `${n}-turned.pdf`).sort());
  console.log(`A folder that may not be written: ${first.items[0].error.code}. The retry saved each file once.`);

  // 2. The worker is killed while a document is open. The window stays, and the same document opens again.
  const session = await run({ do: 'open', handle: handles[0] });
  await run({ do: 'page', session: session.session, page: 0 });
  const killed = app.killWorkers();
  assert.ok(killed > 0, 'No worker was running');
  const reply = await app.call({ do: 'page', session: session.session, page: 0 });
  const answer = reply.refused ? await app.call({ do: 'page', session: session.session, page: 0 }) : reply;
  assert.ok(answer.value, `The document did not come back: ${JSON.stringify(answer.refused)}`);
  console.log(
    `The worker was killed: ${reply.refused ? `the page said ${reply.refused.code}, and the next request worked` : 'the next request worked'}.`,
  );

  // 3. The program itself is killed with an unsaved change. The change is offered again, and the original is as it was.
  const edited = await run({
    do: 'edit',
    session: session.session,
    op: { op: 'rotate-pages', pages: '1', degrees: 90 },
    extras: [],
  });
  assert.equal(edited.dirty, true);
  await wait(3000);
  app.killProgram();
  await app.kill();
  const next = await start();
  const [unsaved] = await next.until(async () => {
    const list = await next.run({ do: 'unsaved' });
    return list.length && list;
  }, 'the offer of unsaved work');
  assert.equal(unsaved.name, 'report.pdf');
  const { session: back } = await next.run({ do: 'recover', id: unsaved.id });
  assert.equal(back.dirty, true);
  assert.equal(back.undo !== null, true, 'The recovered change cannot be undone');
  await next.run({ do: 'close', session: back.session });
  console.log(`The program was killed: ${unsaved.name} came back with ${unsaved.changes} unsaved change.`);
  files.forEach((f, i) => assert.ok(readFileSync(f).equals(originals[i]), `${names[i]}.pdf changed`));
  await app.stop();
  app = undefined;
  failed = false;
  console.log('Failure and retry passed in the packaged program. Every original is unchanged.');
} finally {
  await app?.kill();
  if (failed && process.env.FF_KEEP) console.log(`Kept ${work}`);
  else rmSync(work, { recursive: true, force: true });
}
