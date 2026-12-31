import assert from 'node:assert/strict';
import test from 'node:test';
import { countInstallers, drawCard, SHOW_FROM } from '../scripts/readme-card.mjs';

const asset = (name, download_count) => ({ name, download_count });

test('automatic downloads, test versions and other files are left out', () => {
  const release = {
    tag_name: 'v1.10.0',
    assets: [
      asset('QuireHut-windows-x64-setup.exe', 12),
      asset('QuireHut-windows-x64-setup.exe.sig', 5),
      asset('QuireHut-macos-intel.dmg', 5),
      asset('QuireHut-linux-x64.deb', 9),
      asset('QuireHut-linux-x64-setup.tar.gz', 4),
      asset('QuireHut-media-source.tar', 40),
      asset('latest.json', 900),
    ],
  };
  assert.deepEqual(countInstallers([release, { ...release, draft: true }, { ...release, tag_name: 'v1.0.0' }]), {
    total: 11,
    Windows: 7,
    Mac: 0,
    Linux: 4,
  });
});

test('the card shows downloads only when there are enough of them', () => {
  const card = (total) =>
    drawCard({ version: '1.4.0', date: '2026-12-31T00:44:16Z', count: { total, Windows: total, Mac: 0, Linux: 0 } });
  assert(!card(SHOW_FROM - 1).includes('installer downloads'));
  assert(card(SHOW_FROM).includes('100 installer downloads'));
  assert(card(1).includes('31 December 2026'));
});
