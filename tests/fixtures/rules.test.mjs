import { deepStrictEqual } from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';

test('the commit check removes the lines that tools add and keeps the message', (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'message-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const file = join(dir, 'message');
  const kept = 'Read very dense pages faster\n\nThe session: it is opened once.\nThread-safe reading stays.\n';
  writeFileSync(file, kept + '\nSome-Session: https://example.com/1\nSome-Thread-ID: https://example.com/2\nCo-Authored-By: A <a@example.com>\n');
  execFileSync(process.execPath, ['scripts/rules.mjs', '--message', file]);
  deepStrictEqual(readFileSync(file, 'utf8'), kept);
});
