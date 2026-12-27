import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { root } from '../app.mjs';

export default async function featureFixtures({ home, answer, tool, view, press }) {
  execFileSync('python3', ['-I', join(root, 'tests/fixtures/features/make.py'), home]);
  const file = join(home, 'orders-api.json');
  const source = readFileSync(file, 'utf8');
  await tool('Developer Tools');
  const studio = view().getByRole('region', { name: 'JSON Studio' });
  await answer(file);
  await press('Open');
  await studio.getByText('✓ Valid JSON').waitFor();
  assert.equal(await studio.getByLabel('Input JSON', { exact: true }).inputValue(), source);
  await press('Minify');
  const description = JSON.parse(source);
  assert.equal(await studio.getByLabel('Result', { exact: true }).inputValue(), JSON.stringify(description));
  assert.equal(description.paths['/orders'].get.responses['200'].description, 'Orders on this computer');
  assert.equal(readFileSync(file, 'utf8'), source);
}
