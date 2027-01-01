import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../../', import.meta.url));
const hooks = readFileSync(join(root, 'apps/desktop/src-tauri/installer-standard.nsh'), 'utf8');
const minimum = '101.0.1210.39';

// Execute the hook's control flow with synthetic registry reads. This does not emulate Windows
// or NSIS plugins; unsupported instructions fail instead of silently bypassing a new side effect.
function runHook(registry, silent, state = {}) {
  const defines = Object.fromEntries([...hooks.matchAll(/^!define (\w+) "([^"]*)"/gm)].map((m) => [m[1], m[2]]));
  const validate = hooks.match(/Function ValidateQuireHutRuntime\n([\s\S]*?)\nFunctionEnd/)[1];
  const body = hooks
    .match(/Function CheckQuireHutRuntime\n([\s\S]*?)\nFunctionEnd/)[1]
    .replaceAll('Call ValidateQuireHutRuntime', () => validate);
  const saved = { R0: 'saved R0', R1: 'saved R1', R2: 'saved R2', R3: 'saved R3', R4: 'saved R4', R5: 'saved R5' };
  const vars = { ...saved, QuireHutRuntimeChecked: '', ...state };
  const stack = [];
  const conditions = [];
  const details = [];
  const messages = [];
  const reads = [];
  let exitCode = 0;
  let stopped = '';
  const active = () => conditions.every(Boolean);
  const expand = (text) =>
    text
      .replace(/\$\{(\w+)\}/g, (_, name) => defines[name] ?? `\${${name}}`)
      .replace(/\$(R\d|QuireHutRuntimeChecked)\b/g, (_, name) => vars[name]);
  const value = (token) => expand(token.replace(/^"|"$/g, ''));
  const condition = (expression) => {
    if (expression === '${Silent}') return silent;
    const match = expression.match(/^(\$\w+) S?== ("[^"]*")$/);
    assert.ok(match, `Unsupported condition: ${expression}`);
    return value(match[1]) === value(match[2]);
  };
  for (const raw of body.split('\n')) {
    const line = raw.trim();
    if (!line || line.startsWith(';')) continue;
    let match;
    if ((match = line.match(/^\$\{(If|IfNot)\} (.*)$/))) {
      conditions.push(active() && (match[1] === 'IfNot' ? !condition(match[2]) : condition(match[2])));
      continue;
    }
    if ((match = line.match(/^\$\{OrIf\} (.*)$/))) {
      const previous = conditions.pop();
      conditions.push(active() && (previous || condition(match[1])));
      continue;
    }
    if (line === '${EndIf}') {
      assert.notEqual(conditions.pop(), undefined);
      continue;
    }
    if (!active()) continue;
    if ((match = line.match(/^Push \$(\w+)$/))) stack.push(vars[match[1]]);
    else if ((match = line.match(/^Pop \$(\w+)$/))) {
      assert.ok(stack.length, 'Stack underflow');
      vars[match[1]] = stack.pop();
    } else if ((match = line.match(/^StrCpy \$(\w+) (.*)$/))) vars[match[1]] = value(match[2]);
    else if ((match = line.match(/^ReadRegStr \$(\w+) (HKLM|HKCU) "([^"]+)" "pv"$/))) {
      const key = `${match[2]} ${expand(match[3])}`;
      reads.push(key);
      vars[match[1]] = registry[key] ?? '';
    } else if ((match = line.match(/^\$\{WordFind\} (\$\w+) "\." "\+(\d+)" \$(\w+)$/))) {
      const input = value(match[1]);
      vars[match[3]] = input.split('.').filter(Boolean)[Number(match[2]) - 1] ?? input;
    } else if ((match = line.match(/^IntOp \$(\w+) (\$\w+) & 0xffff$/))) {
      vars[match[1]] = String(Number.parseInt(value(match[2]), 10) & 0xffff);
    } else if ((match = line.match(/^\$\{VersionCompare\} (\$\w+) ("[^"]+") \$(\w+)$/))) {
      const left = value(match[1]).split('.').map(Number);
      const right = value(match[2]).split('.').map(Number);
      const difference = left.map((part, i) => part - right[i]).find((part) => part !== 0) ?? 0;
      vars[match[3]] = difference < 0 ? '2' : difference > 0 ? '1' : '0';
    } else if ((match = line.match(/^DetailPrint "(.*)"$/))) details.push(expand(match[1]));
    else if ((match = line.match(/^MessageBox MB_OK\|MB_ICONEXCLAMATION "(.*)"$/))) messages.push(expand(match[1]));
    else if ((match = line.match(/^SetErrorLevel (\d+)$/))) exitCode = Number(match[1]);
    else if (['Return', 'Abort', 'Quit'].includes(line)) {
      stopped = line;
      break;
    } else assert.fail(`Unsupported instruction: ${line}`);
  }
  assert.deepEqual(stack, [], 'The hook must restore its caller stack');
  for (const [register, original] of Object.entries(saved)) assert.equal(vars[register], original);
  return { vars, details, messages, reads, exitCode, stopped };
}

const client = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';
const keys = [
  `HKLM SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\${client}`,
  `HKLM SOFTWARE\\Microsoft\\EdgeUpdate\\Clients\\${client}`,
  `HKCU Software\\Microsoft\\EdgeUpdate\\Clients\\${client}`,
];

test('the installer uses the same four-part Browser floor as the backend', () => {
  const backend = readFileSync(join(root, 'apps/desktop/src-tauri/src/browser/backend/mod.rs'), 'utf8');
  const parts = backend
    .match(/MIN_WEBVIEW2_VERSION:[^=]+ = \(([^)]+)\)/)[1]
    .split(',')
    .map((part) => Number(part.trim()));
  assert.equal(parts.join('.'), minimum);
  assert.match(hooks, /!define BROWSER_WEBVIEW2_MIN "101\.0\.1210\.39"/);
  assert.match(hooks, /\$\{VersionCompare\} \$R0 "\$\{BROWSER_WEBVIEW2_MIN\}" \$R1/);
});

test('missing WebView2 stops before upgrade work in interactive and silent installs', () => {
  assert.match(hooks, /!define MUI_CUSTOMFUNCTION_GUIINIT CheckQuireHutRuntime/);
  assert.match(hooks, /Section -CheckRuntime\s+Call CheckQuireHutRuntime\s+SectionEnd/);
  assert.ok(hooks.indexOf('Section -CheckRuntime') < hooks.indexOf('!macro NSIS_HOOK_PREINSTALL'));
  assert.doesNotMatch(hooks, /inetc|NSISdl|Exec(?:Wait|Shell)?|URLDownload|powershell|Invoke-WebRequest/i);
  for (const silent of [false, true]) {
    for (const registry of [{}, Object.fromEntries(keys.map((key) => [key, '']))]) {
      const result = runHook(registry, silent);
      assert.equal(result.exitCode, 2);
      assert.equal(result.stopped, silent ? 'Abort' : 'Quit');
      assert.equal(result.messages.length, silent ? 0 : 1);
      assert.equal(result.details.length, 1);
      for (const text of [...result.details, ...result.messages]) {
        assert.match(text, /full offline installer/);
        assert.match(text, /Microsoft WebView2 is missing/);
        assert.match(text, /Setup will not download or update WebView2/);
        assert.match(text, /QuireHut-windows-x64-setup\.exe/);
        assert.match(text, /releases\/latest/);
      }
      assert.equal(result.reads.length, 3);
    }
  }
});

test('a zero or malformed registration without a valid alternative directs users to repair WebView2, not Full', () => {
  const invalid = [
    '0.0.0.0',
    'unknown',
    '145.0.1000',
    '145.0.1000.0.1',
    '145..1000.0',
    '145.0.1000.0 beta',
    '145.+0.1000.0',
    '145.0.1000.-1',
    '0101.0.1210.39',
    '65536.0.0.0',
    '145.0.1000.4294967296',
  ];
  for (const silent of [false, true]) {
    for (const key of keys) {
      for (const version of invalid) {
        const result = runHook({ [key]: version }, silent);
        assert.equal(result.exitCode, 2, version);
        assert.equal(result.stopped, silent ? 'Abort' : 'Quit');
        assert.deepEqual(result.reads, keys);
        assert.equal(result.messages.length, silent ? 0 : 1);
        assert.equal(result.details.length, 1);
        for (const text of [...result.details, ...result.messages]) {
          assert.match(text, /could not verify the Microsoft WebView2 version/);
          assert.match(text, /repair WebView2.*administrator/i);
          assert.doesNotMatch(text, /missing|full offline|setup\.exe|releases\/latest/i);
          assert.match(text, /Setup will not download or update WebView2/);
          assert.ok(!text.includes(version));
        }
      }
    }
  }
});

test('a valid machine or user runtime wins over missing or malformed entries and only old versions warn', () => {
  const versions = [
    ['99.0.9999.99', true],
    ['100.9.9999.99', true],
    ['101.0.1209.999', true],
    ['101.0.1210.9', true],
    ['101.0.1210.38', true],
    [minimum, false],
    ['101.0.1210.40', false],
    ['101.0.1210.100', false],
    ['101.0.1211.0', false],
    ['101.1.0.0', false],
    ['102.0.0.0', false],
    ['145.0.1000.0', false],
    ['65535.65535.65535.65535', false],
  ];
  for (const silent of [false, true]) {
    for (const [index, key] of keys.entries()) {
      for (const [version, outdated, invalid] of versions.flatMap(([version, outdated]) =>
        ['', '0.0.0.0', 'unknown'].map((invalid) => [version, outdated, invalid]),
      )) {
        const registry = Object.fromEntries(keys.slice(0, index).map((prior) => [prior, invalid]));
        registry[key] = version;
        const result = runHook(registry, silent);
        assert.equal(result.exitCode, 0, `${version} must not block installation`);
        assert.equal(result.stopped, '');
        assert.deepEqual(result.reads, keys.slice(0, index + 1));
        assert.equal(result.details.length, outdated ? 1 : 0, version);
        assert.equal(result.messages.length, outdated && !silent ? 1 : 0, version);
        if (outdated) {
          assert.ok(result.details[0].includes(version));
          assert.ok(result.details[0].includes(minimum));
          assert.match(result.details[0], /The other tools can still be installed/);
          assert.match(result.details[0], /Setup will not download or update WebView2/);
          for (const text of [...result.details, ...result.messages]) {
            assert.match(text, /administrator/);
            assert.match(text, /Browser trials/);
            assert.match(text, /1\.3\.0 or 1\.3\.1.*copy.*addresses.*save.*drafts.*articles.*close Browser/i);
            assert.match(text, /Updating WebView2 will not enable Browser in this version/);
            assert.doesNotMatch(text, /setup\.exe|releases\/latest|full offline/i);
          }
        }
        const repeated = runHook(registry, silent, result.vars);
        assert.equal(repeated.stopped, 'Return');
        assert.deepEqual(repeated.reads, []);
        assert.deepEqual(repeated.messages, []);
        assert.deepEqual(repeated.details, []);
      }
    }
  }
});

test('the standard installer hooks compile with Modern UI and shared upgrade hooks', (t) => {
  const probe = spawnSync('makensis', ['-VERSION'], { encoding: 'utf8' });
  if (probe.error?.code === 'ENOENT') return t.skip('makensis is not installed');
  assert.equal(probe.status, 0, probe.stderr);
  const scratch = join(root, '.amp/in/orb-backup');
  mkdirSync(scratch, { recursive: true });
  const work = mkdtempSync(join(scratch, 'windows-runtime-'));
  try {
    const source = `
Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"
!define TAURIDIR "${join(root, 'apps/desktop/src-tauri')}"
!macro CheckIfAppIsRunning path name
  DetailPrint "Checking \${name}"
!macroend
!macro UPDATEFILEASSOC
  DetailPrint "Updating associations"
!macroend
!include "\${TAURIDIR}/installer-standard.nsh"
Name "Runtime hook fixture"
OutFile "${join(work, 'runtime.exe')}"
RequestExecutionLevel user
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
Section "Install"
  !insertmacro NSIS_HOOK_PREINSTALL
  !insertmacro NSIS_HOOK_POSTINSTALL
  WriteUninstaller "$INSTDIR/uninstall.exe"
SectionEnd
Section "Uninstall"
  !insertmacro NSIS_HOOK_POSTUNINSTALL
SectionEnd
`;
    const input = join(work, 'runtime.nsi');
    writeFileSync(input, source);
    const result = spawnSync('makensis', ['-WX', '-V3', input], { encoding: 'utf8' });
    assert.equal(result.status, 0, result.stdout + result.stderr);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
});
