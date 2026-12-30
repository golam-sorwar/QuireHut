import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../../', import.meta.url));
const script = join(root, 'scripts/test-linux-setup.py');

// Exercise the release test's real comparisons and deletion order without requiring GTK.
// Only the window and desktop-entry reader are stand-ins; payloads are real files.
const driver = String.raw`
import json
import os
import runpy
import shutil
import sys
from pathlib import Path
from types import ModuleType, SimpleNamespace

script, work, mode = sys.argv[1:]
work = Path(work)
install = ModuleType("install")
install.SOURCE = work / "Extracted setup"
install.APP = work / "User data" / "QuireHut.AppImage"
install.ENTRY = work / "User data" / "QuireHut.desktop"
calls = []

def copy():
    calls.append("install")
    install.APP.parent.mkdir(exist_ok=True)
    shutil.copyfile(install.SOURCE / install.APP.name, install.APP)
    install.APP.chmod(0o755)
    if (mode == "installed" and len(calls) == 1) or (mode == "upgrade" and len(calls) == 2):
        data = install.APP.read_bytes()
        install.APP.write_bytes(data[:-1] + b"!")
    os.utime(install.APP, ns=(1_000_000_000, 1_000_000_000))

class Setup:
    def __init__(self):
        self.done = False
        self.action = SimpleNamespace(clicked=self.click, get_sensitive=lambda: True,
                                      get_label=lambda: "Update" if install.APP.exists() else "Install")
        self.info = SimpleNamespace(get_text=lambda: "Synthetic installation failed")

    def click(self):
        copy()
        self.done = True

    def show_all(self):
        pass

config = Path(script).resolve().parents[1] / "apps/desktop/src-tauri/tauri.conf.json"
types = json.loads(config.read_text())["bundle"]["fileAssociations"]
launcher = SimpleNamespace(supports_files=lambda: True,
                           get_commandline=lambda: f'"{install.APP}" %F',
                           get_supported_types=lambda: [t["mimeType"] for t in types])
repository = ModuleType("gi.repository")
repository.Gio = SimpleNamespace(DesktopAppInfo=SimpleNamespace(new_from_filename=lambda _: launcher))
sys.modules["gi"] = ModuleType("gi")
sys.modules["gi.repository"] = repository
install.Setup = Setup
install.install = copy
install.Gtk = SimpleNamespace(main=lambda: None, main_quit=lambda: None)
install.GLib = SimpleNamespace(timeout_add=lambda *_: None, timeout_add_seconds=lambda *_: None)
sys.modules["install"] = install
source = install.SOURCE / install.APP.name
reference = work / "Probed image.AppImage"
# Identical size and timestamp must not make different bytes pass a shallow comparison.
os.utime(source, ns=(1_000_000_000, 1_000_000_000))
os.utime(reference, ns=(1_000_000_000, 1_000_000_000))
if mode == "missing-reference":
    reference.unlink()
sys.argv = [script] if mode == "missing-argument" else [script, str(reference)]
try:
    runpy.run_path(script, run_name="__main__")
finally:
    print(json.dumps(calls))
`;

function fixture(t, mode) {
  const work = mkdtempSync(join(tmpdir(), 'qh linux setup & (test) '));
  t.after(() => rmSync(work, { recursive: true, force: true }));
  const source = join(work, 'Extracted setup', 'QuireHut.AppImage');
  const reference = join(work, 'Probed image.AppImage');
  const installed = join(work, 'User data', 'QuireHut.AppImage');
  mkdirSync(join(work, 'Extracted setup'));
  const bytes = Buffer.concat([Buffer.alloc(1024 * 1024, 42), Buffer.from('reference')]);
  writeFileSync(reference, bytes);
  const embedded = Buffer.from(bytes);
  if (mode === 'embedded') embedded[embedded.length - 1] = 33;
  writeFileSync(source, embedded);
  const result = spawnSync(process.platform === 'win32' ? 'python' : 'python3', ['-B', '-c', driver, script, work, mode], {
    encoding: 'utf8',
    timeout: 10000,
  });
  assert.ifError(result.error);
  return { ...result, source, reference, installed, bytes, calls: JSON.parse(result.stdout.trim()) };
}

test('identical setup payloads keep the install, upgrade and missing-source checks', (t) => {
  const result = fixture(t, 'equal');
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(result.calls, ['install', 'install', 'install']);
  assert.equal(existsSync(result.source), false);
  assert.deepEqual(readFileSync(result.installed), result.bytes);
});

for (const [mode, message, count] of [
  ['embedded', 'Setup embeds a different AppImage', 0],
  ['installed', 'Setup installed a different AppImage', 1],
  ['upgrade', 'Setup upgrade installed a different AppImage', 2],
]) {
  test(`different ${mode} bytes are refused before removing the setup source`, (t) => {
    const result = fixture(t, mode);
    assert.notEqual(result.status, 0);
    assert.ok(result.stderr.includes(message), result.stderr);
    assert.equal(result.calls.length, count);
    assert.equal(existsSync(result.source), true);
    assert.deepEqual(readFileSync(result.reference), result.bytes);
  });
}

for (const mode of ['missing-argument', 'missing-reference']) {
  test(`${mode} cannot silently skip the AppImage comparisons`, (t) => {
    const result = fixture(t, mode);
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, mode === 'missing-argument' ? /Usage:/ : /FileNotFoundError/);
    assert.deepEqual(result.calls, []);
    assert.equal(existsSync(result.source), true);
  });
}

test('the release probes the separate AppImage before passing it to the setup test', () => {
  const workflow = readFileSync(join(root, '.github/workflows/release.yml'), 'utf8');
  const [setup, wizard] = workflow.split('  try-linux:')[1].split('- name: Test the Linux setup wizard');
  assert.match(setup, /apt-get .*install .*\blibegl1\b/);
  const step = wizard.split('- *try')[0];
  assert.match(step, /import \{ checkBrowserBuild \} from '\.\/scripts\/package\.mjs'/);
  assert.match(step, /checkBrowserBuild\(`\$\{process\.env\.GITHUB_WORKSPACE\}\/installers\/QuireHut-linux-x64\.AppImage`\)/);
  assert.match(step, /test-linux-setup\.py" "\$GITHUB_WORKSPACE\/installers\/QuireHut-linux-x64\.AppImage"/);
  assert.ok(step.indexOf('checkBrowserBuild(') < step.indexOf('test-linux-setup.py'));
});
