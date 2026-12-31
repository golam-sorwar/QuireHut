import assert from 'node:assert/strict';
import { appendFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

/** A large JSON file is checked in sections with counts, says where it breaks, and stops at once when asked. */
export default async function jsonStream({ page, tool, view, press, answer, out, shot }) {
  await tool('Developer Tools');
  const studio = view().getByRole('region', { name: 'JSON Studio' });
  const input = studio.getByLabel('Input JSON', { exact: true });
  await input.fill('{"keep":1}');
  const row = '{"id":9007199254740993,"name":"Made-up person","tags":["a","b"]}';
  // Everything on one line, as many programs write it.
  const file = join(out, 'large.json');
  writeFileSync(file, '[' + Array(60000).fill(row).join(',') + ']');
  await answer(file);
  await press('Open');
  const scan = studio.getByLabel('JSON inspection');
  await scan.getByText('Inspection complete.').waitFor({ timeout: 30000 });
  assert.match(await scan.innerText(), /60,000 records · 60,000 objects · 60,001 lists/);
  await shot('json-stream');

  const broken = join(out, 'broken.json');
  writeFileSync(broken, '[\n' + Array(60000).fill(row).join(',\n') + ',\n]');
  await answer(broken);
  await press('Open');
  await scan.getByText('Line 60002, column 1:', { exact: false }).waitFor({ timeout: 30000 });

  const long = join(out, 'long.jsonl');
  for (let i = 0; i < 40; i++) appendFileSync(long, (row + '\n').repeat(30000));
  await answer(long);
  let parts = 0;
  page.on('request', (request) => (parts += Number((request.postData() ?? '').includes('devtools.logPage'))));
  await press('Open');
  const lines = studio.getByLabel('JSON Lines inspection');
  await page.waitForFunction(() => document.querySelector('[aria-label="JSON Lines checked"]')?.value > 0);
  const took = await lines.getByRole('button', { name: 'Cancel inspection' }).evaluate(async (button) => {
    const began = performance.now();
    button.click();
    while (!document.body.innerText.includes('Cancelled. Counts are partial.')) await new Promise(requestAnimationFrame);
    return performance.now() - began;
  });
  assert.ok(took < 150, `Cancel is said within 150 ms, not ${took}`);
  const asked = parts;
  assert.ok(asked > 0);
  await page.waitForTimeout(1000);
  assert.equal(parts, asked, 'no part is read after the cancel');
  assert.equal(await input.inputValue(), '{"keep":1}');
}
