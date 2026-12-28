import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { createReadStream, mkdtempSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { manifests, verifyInstaller } from '../tests/fixtures/upgrade.mjs';
import { curl } from './download.mjs';

export async function downloadInstaller(name, version, end, options) {
  const former = `https://github.com/golam-sorwar/QuireHut/releases/download/v${version}`;
  const earlier = mkdtempSync(join(tmpdir(), 'ff-old-'));
  const n = `QuireHut-${name}${end}`;
  const get = (f, limit) => {
    const target = join(earlier, f);
    curl(['--max-time', '300', '--max-filesize', String(limit), '-o', target, `${former}/${f}`], options);
    return target;
  };
  const sums = readFileSync(get('SHA256SUMS.txt', 1 << 20));
  assert.equal(createHash('sha256').update(sums).digest('hex'), manifests[version], 'The published checksum list changed');
  const installer = get(n, 1 << 30);
  await verifyInstaller(n, createReadStream(installer), sums, manifests[version]);
  return installer;
}
