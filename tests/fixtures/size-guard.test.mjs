import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { duplicateLibraries } from '../../scripts/size-guard.mjs';
import { linkSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../../', import.meta.url));
const guardScript = join(root, 'scripts/size-guard.mjs');
const MiB = 1024 * 1024;

test('installed library audit distinguishes duplicates, hard links and equal length files', async (t) => {
  const { pkgDir } = makeFixture(t);
  const original = join(pkgDir, 'a.so.1.0');
  writeFileSync(original, 'one');
  linkSync(original, join(pkgDir, 'alias.so'));
  writeFileSync(join(pkgDir, 'b.dylib'), 'two');
  writeFileSync(join(pkgDir, 'notes.txt'), 'one');
  assert.deepEqual(await duplicateLibraries(pkgDir), []);
  writeFileSync(join(pkgDir, 'c.DLL'), 'one');
  assert.deepEqual(await duplicateLibraries(pkgDir), [{ original: 'a.so.1.0', file: 'c.DLL', bytes: 3 }]);
});

test('shipped Rust dependencies omit unused ONNX attention and ZIP encoders', () => {
  // notices.mjs --check verifies this inventory against the resolved trees of all three platforms.
  const { components } = JSON.parse(readFileSync(join(root, 'sbom.cdx.json'), 'utf8'));
  const crates = new Set(components.filter((c) => c.purl?.startsWith('pkg:cargo/')).map((c) => c.name));
  assert.ok(crates.has('tract-onnx') && crates.has('zip'));
  assert.ok(!crates.has('tract-transformers'), 'The approved image models need no attention operators');
  assert.ok(!crates.has('zopfli'), 'ZIP writers use the default Deflate level or store precompressed data');
});

function runGuard(args, env = process.env) {
  return spawnSync(process.execPath, [guardScript, ...args], {
    cwd: root,
    env,
    encoding: 'utf8',
  });
}

function makeFixture(t) {
  const work = mkdtempSync(join(tmpdir(), 'qh-size-guard-'));
  t.after(() => rmSync(work, { recursive: true, force: true }));
  const pkgDir = join(work, 'bundle');
  const assetsDir = join(pkgDir, 'assets');
  mkdirSync(assetsDir, { recursive: true });
  writeFileSync(join(pkgDir, 'index.html'), Buffer.alloc(1024, 0x61));
  writeFileSync(join(assetsDir, 'app-Ab12Cd34.js'), Buffer.alloc(512 * 1024, 0x62));
  writeFileSync(join(assetsDir, 'icon.png'), Buffer.alloc(256 * 1024, 0x63));
  const baseline = join(work, 'size-baseline.json');

  const update = runGuard(['--dir', pkgDir, '--target', 'fixture', '--baseline', baseline, '--update']);
  assert.equal(update.status, 0, update.stderr);
  return { work, pkgDir, assetsDir, baseline };
}

test('matching or smaller directory passes with exit 0 and lists parts with sizes', (t) => {
  const { pkgDir, assetsDir, baseline } = makeFixture(t);

  const same = runGuard(['--dir', pkgDir, '--target', 'fixture', '--baseline', baseline]);
  assert.equal(same.status, 0, same.stderr);
  assert.match(same.stdout, /assets\s+786432\s+0\.75 MiB/);
  assert.match(same.stdout, /index\.html\s+1024\s+0\.00 MiB/);
  assert.match(same.stdout, /Total\s+787456\s+0\.75 MiB/);
  assert.match(same.stdout, /PASS:/);

  // Shrink a file and confirm smaller total also passes cleanly.
  writeFileSync(join(assetsDir, 'icon.png'), Buffer.alloc(64 * 1024, 0x63));
  const smaller = runGuard(['--dir', pkgDir, '--target', 'fixture', '--baseline', baseline]);
  assert.equal(smaller.status, 0, smaller.stderr);
  assert.match(smaller.stdout, /PASS:/);
});

test('adding a stray file larger than 3 MiB fails and reports its exact filename sorted by largest growth', (t) => {
  const { pkgDir, assetsDir, baseline } = makeFixture(t);

  // Add a small extra file and a 3.5 MiB stray file.
  writeFileSync(join(assetsDir, 'minor-note.txt'), Buffer.alloc(4096, 0x64));
  writeFileSync(join(pkgDir, 'accidental-debug-dump.bin'), Buffer.alloc(Math.round(3.5 * MiB), 0x78));

  const res = runGuard(['--dir', pkgDir, '--target', 'fixture', '--baseline', baseline]);
  assert.notEqual(res.status, 0, 'Expected non-zero exit for unapproved > 3 MiB growth');
  const combined = `${res.stdout}\n${res.stderr}`;
  assert.match(combined, /FAIL:/);
  assert.match(combined, /accidental-debug-dump\.bin/);
  assert.match(combined, /assets\/minor-note\.txt/);
  assert.ok(
    res.stderr.indexOf('accidental-debug-dump.bin') < res.stderr.indexOf('assets/minor-note.txt'),
    'Largest growth file should be reported first',
  );
});

test('a shrinking installer cannot hide another download growing past three MB', (t) => {
  const { pkgDir, baseline } = makeFixture(t);
  const args = ['--package', pkgDir, '--target', 'windows-x64', '--baseline', baseline];
  const standard = join(pkgDir, 'QuireHut-windows-x64-standard-setup.exe');
  const full = join(pkgDir, 'QuireHut-windows-x64-setup.exe');
  writeFileSync(standard, Buffer.alloc(1000));
  writeFileSync(full, Buffer.alloc(4000000));
  assert.equal(runGuard([...args, '--update']).status, 0);
  writeFileSync(full, Buffer.alloc(1000));
  writeFileSync(standard, Buffer.alloc(3001000));
  assert.equal(runGuard(args).status, 0);
  writeFileSync(standard, Buffer.alloc(3001001));
  const result = runGuard(args);
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /standard-setup\.exe.*3000001/);
  assert.notEqual(runGuard([...args, '--max-growth-mib', '3']).status, 0);
  assert.equal(runGuard([...args, '--reason', 'Added offline format support']).status, 0);

  writeFileSync(standard, Buffer.alloc(2001000));
  writeFileSync(full, Buffer.alloc(5000001));
  const combined = runGuard([...args, '--max-growth-bytes', '3000000']);
  assert.equal(combined.status, 1);
  assert.match(combined.stderr, /windows-x64" grew by \+3000001/);
});

test('a growth reason cannot excuse a missing installer or a missing size for a new installer', (t) => {
  const { pkgDir, baseline } = makeFixture(t);
  const args = ['--package', pkgDir, '--target', 'macos-intel', '--baseline', baseline];
  const check = [...args, '--allow-missing-baseline', '--reason', 'Approved growth'];
  const image = join(pkgDir, 'QuireHut-macos-intel.dmg');
  writeFileSync(image, 'image');
  const missing = runGuard(check);
  assert.equal(missing.status, 1);
  assert.match(missing.stderr, /no baseline recorded.*macos-intel/i);
  assert.equal(runGuard([...args, '--update']).status, 0);
  const extra = join(pkgDir, 'extra.dmg');
  writeFileSync(extra, 'new');
  const added = runGuard(check);
  assert.equal(added.status, 1);
  assert.match(added.stderr, /baseline.*extra\.dmg/i);
  rmSync(extra);
  writeFileSync(image, '');
  assert.equal(runGuard(check).status, 1);
  rmSync(image);
  const removed = runGuard(check);
  assert.equal(removed.status, 1);
  assert.match(removed.stderr, /missing.*QuireHut-macos-intel\.dmg/i);
});

test('release targets require every collected installer even if it is absent from both lists', (t) => {
  const { work, baseline } = makeFixture(t);
  const dir = join(work, 'installers');
  mkdirSync(dir);
  const args = ['--package', dir, '--target', 'windows-x64', '--baseline', baseline];
  writeFileSync(join(dir, 'QuireHut-windows-x64-setup.exe'), 'offline');
  assert.equal(runGuard([...args, '--update']).status, 0);
  const missing = runGuard(args);
  assert.equal(missing.status, 1);
  assert.match(missing.stderr, /missing.*QuireHut-windows-x64-standard-setup\.exe/i);
  writeFileSync(join(dir, 'QuireHut-windows-x64-standard-setup.exe'), 'standard');
  const unmatched = runGuard([...args, '--reason', 'Approved growth']);
  assert.equal(unmatched.status, 1);
  assert.match(unmatched.stderr, /baseline.*QuireHut-windows-x64-standard-setup\.exe/i);
});

test('growth at or below 3 MiB passes cleanly', (t) => {
  const { pkgDir, baseline } = makeFixture(t);

  // Exact 3 MiB boundary (3 * 1024 * 1024 bytes) is allowed without a reason.
  writeFileSync(join(pkgDir, 'within-budget.bin'), Buffer.alloc(3 * MiB, 0x65));

  const res = runGuard(['--dir', pkgDir, '--target', 'fixture', '--baseline', baseline]);
  assert.equal(res.status, 0, res.stderr);
  assert.match(res.stdout, /within-budget\.bin\s+3145728\s+3\.00 MiB/);
  assert.match(res.stdout, /PASS:/);
});

test('growth above 3 MiB passes with an explicit written reason via CLI, growth file, or baseline', (t) => {
  const { work, pkgDir, baseline } = makeFixture(t);

  writeFileSync(join(pkgDir, 'new-model.onnx'), Buffer.alloc(4 * MiB, 0x66));

  // 1. Written reason passed on CLI.
  const cliReason = 'Bundle updated offline OCR language pack';
  const viaCli = runGuard([
    '--package',
    pkgDir,
    '--target',
    'fixture',
    '--baseline',
    baseline,
    '--reason',
    cliReason,
  ]);
  assert.equal(viaCli.status, 0, viaCli.stderr);
  assert.match(viaCli.stdout, /PASS:.*approved with reason/);
  assert.match(viaCli.stdout, new RegExp(cliReason));

  // 2. Written reason provided via growth JSON file.
  const growthFile = join(work, 'size-growth.json');
  const fileReason = 'Approved bundled engine update for release';
  writeFileSync(growthFile, JSON.stringify({ targets: { fixture: { reason: fileReason } } }));
  const viaFile = runGuard([
    '--dir',
    pkgDir,
    '--target',
    'fixture',
    '--baseline',
    baseline,
    '--growth-file',
    growthFile,
  ]);
  assert.equal(viaFile.status, 0, viaFile.stderr);
  assert.match(viaFile.stdout, new RegExp(fileReason));

  // 3. Written reason stored in the baseline entry.
  const baselineDoc = JSON.parse(readFileSync(baseline, 'utf8'));
  const baselineReason = 'Recorded baseline exception for offline dictionary';
  baselineDoc.targets.fixture.reason = baselineReason;
  writeFileSync(baseline, JSON.stringify(baselineDoc, null, 2));
  const viaBaseline = runGuard(['--dir', pkgDir, '--target', 'fixture', '--baseline', baseline]);
  assert.equal(viaBaseline.status, 0, viaBaseline.stderr);
  assert.match(viaBaseline.stdout, new RegExp(baselineReason));
});

test('missing target baseline fails strictly by default and reports sizes with --allow-missing-baseline', (t) => {
  const { work, pkgDir, baseline } = makeFixture(t);
  const summaryFile = join(work, 'step-summary.md');

  const strict = runGuard(['--package', pkgDir, '--target', 'unrecorded-target', '--baseline', baseline]);
  assert.notEqual(strict.status, 0);
  assert.match(strict.stderr, /no baseline recorded/i);

  const reportOnly = runGuard(
    ['--package', pkgDir, '--target', 'unrecorded-target', '--baseline', baseline, '--allow-missing-baseline', '--summary'],
    { ...process.env, GITHUB_STEP_SUMMARY: summaryFile },
  );
  assert.equal(reportOnly.status, 0, reportOnly.stderr);
  assert.match(reportOnly.stdout, /Size breakdown for "unrecorded-target"/);
  const summary = readFileSync(summaryFile, 'utf8');
  assert.match(summary, /### Size guard: `unrecorded-target`/);
  assert.match(summary, /\| `assets` \| 786432 \| 0\.75 MiB \|/);
});

test('release workflow wires size-guard checks for desktop assets and collected installers', () => {
  const releaseYml = readFileSync(join(root, '.github/workflows/release.yml'), 'utf8');
  assert.match(releaseYml, /node scripts\/size-guard\.mjs --dir apps\/desktop\/dist --target desktop-dist/);
  assert.match(releaseYml, /node scripts\/size-guard\.mjs --package installers --target \$\{\{ matrix\.name \}\}/);
});
