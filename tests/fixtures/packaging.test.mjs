import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../../', import.meta.url));

test('standard Windows installer checks WebView2 offline without downloading and shares hooks', () => {
  const std = readFileSync(join(root, 'apps/desktop/src-tauri/installer-standard.nsh'), 'utf8');
  const full = readFileSync(join(root, 'apps/desktop/src-tauri/installer.nsh'), 'utf8');
  const common = readFileSync(join(root, 'apps/desktop/src-tauri/installer-common.nsh'), 'utf8');

  assert.match(std, /!include "installer-common\.nsh"/);
  assert.match(full, /!include "installer-common\.nsh"/);
  assert.match(std, /F3017226-FE2A-4295-8BDF-00C3A9A7E4C5/);
  assert.match(std, /SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients/);
  assert.match(std, /SOFTWARE\\Microsoft\\EdgeUpdate\\Clients/);
  assert.match(std, /Software\\Microsoft\\EdgeUpdate\\Clients/);
  assert.match(std, /This computer needs the full offline installer\./);
  assert.match(std, /QuireHut-windows-x64-setup\.exe/);
  assert.match(std, /https:\/\/github\.com\/golam-sorwar\/QuireHut\/releases\/latest/);
  assert.match(std, /\bAbort\b/);
  assert.doesNotMatch(std, /inetc|NSISdl|curl|Invoke-WebRequest|powershell|URLDownload/i);
  assert.match(common, /NSIS_HOOK_POSTINSTALL/);
  assert.match(common, /NSIS_HOOK_POSTUNINSTALL/);
});

test('packaging and collection scripts produce both Windows installers with stable names', () => {
  const pkg = readFileSync(join(root, 'scripts/package.mjs'), 'utf8');
  const collect = readFileSync(join(root, 'scripts/collect.mjs'), 'utf8');
  assert.match(pkg, /webviewInstallMode:\s*\{\s*type:\s*'skip'\s*\}/);
  assert.match(pkg, /installer-standard\.nsh/);
  assert.match(collect, /nsis:\s*'-setup\.exe'/);
  assert.match(collect, /'nsis-standard':\s*'-standard-setup\.exe'/);
});
