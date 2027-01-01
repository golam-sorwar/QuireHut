import { deepEqual, equal, throws } from 'node:assert/strict';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { prepareFixtures, runWorkflows } from '../ui/workflows.mjs';

test('a workflow can change a fixture without changing another workflow or its template', (t) => {
  const home = mkdtempSync(join(tmpdir(), 'ff-copy-'));
  t.after(() => rmSync(home, { recursive: true, force: true }));
  const template = join(home, 'template'),
    first = join(home, 'first'),
    second = join(home, 'second');
  mkdirSync(template);
  writeFileSync(join(template, 'survey.pdf'), 'original');
  prepareFixtures(first, template);
  prepareFixtures(second, template);
  writeFileSync(join(first, 'survey.pdf'), 'changed');
  for (const dir of [template, second]) equal(readFileSync(join(dir, 'survey.pdf'), 'utf8'), 'original');
  symlinkSync(first, join(template, 'link'), 'junction');
  throws(() => prepareFixtures(join(home, 'third'), template), /regular files/);
});

test('the large workbooks run apart and every selected workflow runs once even after failures', async () => {
  const names = ['small', 'workbook-fill', 'another', 'workbook-million', 'document-random'];
  const seen = [];
  let readingBook = false;
  let active = 0;
  let peak = 0;
  const failures = await runWorkflows(names, 3, async (name, index) => {
    equal(name, names[index]);
    seen.push(index);
    peak = Math.max(peak, ++active);
    const book = name.startsWith('workbook-');
    if (book) {
      equal(readingBook, false);
      readingBook = true;
    }
    await Promise.resolve();
    if (book) readingBook = false;
    active--;
    return Number(index < 2);
  });
  deepEqual(seen.slice(0, 3), [1, 4, 0]);
  deepEqual(seen.sort(), [0, 1, 2, 3, 4]);
  equal(peak, 3);
  equal(failures, 2);
});
