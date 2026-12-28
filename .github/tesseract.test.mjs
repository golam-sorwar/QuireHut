import { test } from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { holdTessdata, restoreTessdata } from '../scripts/tesseract.mjs';

test('language files already on disk survive a rebuild of the recognition engine folder', (t) => {
  const root = mkdtempSync(join(tmpdir(), 'tesseract-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const folder = join(root, 'tesseract');
  mkdirSync(join(folder, 'tessdata'), { recursive: true });
  writeFileSync(join(folder, 'tessdata', 'eng.traineddata'), 'kept language');
  writeFileSync(join(folder, 'quirehut-tesseract'), 'old engine');
  const held = holdTessdata(folder);
  rmSync(folder, { recursive: true, force: true });
  mkdirSync(folder, { recursive: true });
  writeFileSync(join(folder, 'quirehut-tesseract'), 'rebuilt engine');
  restoreTessdata(folder, held);
  assert.equal(readFileSync(join(folder, 'tessdata', 'eng.traineddata'), 'utf8'), 'kept language');
  assert.equal(readFileSync(join(folder, 'quirehut-tesseract'), 'utf8'), 'rebuilt engine');
  assert.equal(existsSync(held), false);
});

test('a rebuild with no language files leaves the engine folder empty of tessdata', (t) => {
  const root = mkdtempSync(join(tmpdir(), 'tesseract-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const folder = join(root, 'tesseract');
  mkdirSync(folder, { recursive: true });
  assert.equal(holdTessdata(folder), null);
  restoreTessdata(folder, null);
  assert.equal(existsSync(join(folder, 'tessdata')), false);
});
