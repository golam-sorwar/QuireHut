import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = fileURLToPath(new URL('../../', import.meta.url));
const helper = pathToFileURL(join(root, 'scripts/build-log.mjs')).href;
const read = (file) => readFileSync(join(root, file), 'utf8');

/** Runs a small build script in a process of its own, as its console is what matters here. */
function build(t, lines, env = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'qh build log & '));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const script = join(dir, 'build.mjs');
  writeFileSync(script, `import { buildLog } from ${JSON.stringify(helper)};\nconst log = buildLog('engine', ${JSON.stringify(dir)});\n${lines}`);
  const done = spawnSync(process.execPath, [script], { encoding: 'utf8', env: { ...process.env, ...env } });
  return { ...done, log: readFileSync(join(dir, 'engine.log'), 'utf8'), file: join(dir, 'engine.log') };
}
const child = (code) => `log.run(process.execPath, ['-e', ${JSON.stringify(code)}]);\n`;

test('the output of an engine build goes to its file and the console only names the parts', (t) => {
  const done = build(
    t,
    `log.part('svtav1');\n${child("console.log('compiled'); console.error('warning: from the library')")}console.warn('a warning of our own');\n`,
  );
  assert.equal(done.status, 0, done.stderr);
  assert.match(done.log, /compiled/);
  assert.match(done.log, /warning: from the library/);
  assert.match(done.log, /^\$ .*-e/m);
  assert.match(done.stdout, /Building svtav1/);
  assert.ok(done.stdout.includes(done.file));
  assert.doesNotMatch(done.stdout + done.stderr, /compiled|from the library/);
  assert.match(done.stderr, /a warning of our own/);
});

test('a failed engine build shows the last 200 lines, says where the rest is and still fails', (t) => {
  const done = build(t, `${child("for (let i = 1; i <= 500; i++) console.log('line ' + i); process.exitCode = 3")}console.log('went on');\n`);
  assert.notEqual(done.status, 0);
  const shown = [...done.stderr.matchAll(/^line (\d+)$/gm)].map((m) => Number(m[1]));
  assert.deepEqual([shown[0], shown.at(-1), shown.length], [301, 500, 200]);
  assert.ok(done.stderr.includes(done.file));
  assert.doesNotMatch(done.stdout, /went on/);
  assert.equal(done.log.match(/^line \d+$/gm).length, 500);
});

test('an engine build is not given anything secret, so its log can be published', (t) => {
  const secrets = {
    GH_TOKEN: 'hush-1',
    ACTIONS_RUNTIME_TOKEN: 'hush-2',
    TAURI_SIGNING_PRIVATE_KEY: 'hush-3',
    TAURI_SIGNING_PRIVATE_KEY_PASSWORD: 'hush-4',
    APPLE_CERTIFICATE: 'hush-5',
    APPLE_ID: 'hush-6',
    QH_MAC_P12: 'hush-7',
    QH_MAC_PASSWORD: 'hush-8',
    RELEASE_PR_TOKEN: 'hush-9',
    HTTPS_PROXY: 'http://user:hush-10@localhost',
  };
  const show = "console.log(JSON.stringify(process.env))";
  const done = build(t, `${child(show)}log.run(process.execPath, ['-e', ${JSON.stringify(show)}], { env: { ...process.env, CC: 'clang' } });\n`, {
    ...secrets,
    CMAKE_GENERATOR: 'Ninja',
  });
  assert.equal(done.status, 0, done.stderr);
  assert.doesNotMatch(done.log + done.stdout + done.stderr, /hush/);
  assert.match(done.log, /"CMAKE_GENERATOR":"Ninja"/);
  assert.match(done.log, /"CC":"clang"/);
  assert.match(done.log, /"PATH"/i);
});

test('both engine scripts keep compilers in the log, and the published sources hold every part of the build', () => {
  const ffmpeg = read('scripts/ffmpeg.mjs');
  const tesseract = read('scripts/tesseract.mjs');
  assert.doesNotMatch(ffmpeg, /stdio: 'inherit'|execFileSync/);
  for (const program of ['tar', 'cmake']) assert.doesNotMatch(tesseract, new RegExp(`(?<!log\\.)run\\('${program}'`));
  const sources = ffmpeg.slice(ffmpeg.indexOf("args[0] === '--sources'"));
  for (const [, file] of ffmpeg.matchAll(/from '\.\/(.+?)'/g)) assert.ok(sources.includes(`'${file}'`), file);
  for (const file of ['scripts/ffmpeg.mjs', 'scripts/tesseract.mjs', 'scripts/build-log.mjs']) execFileSync(process.execPath, ['--check', join(root, file)]);
});

test('the engines are built in a neutral folder, as its name stays inside the programs', () => {
  const place = (name) => read(`scripts/${name}`).match(/const at = .*'ff-(?:media|engine)'\);/)[0];
  // Windows has no such folder. Its media engine is built on Linux.
  assert.equal(place('ffmpeg.mjs'), "const at = process.env.FF_MEDIA_WORK ?? join('/tmp', 'ff-media');");
  assert.equal(place('tesseract.mjs'), "const at = join(windows ? tmpdir() : '/tmp', 'ff-engine');");
});

test('a change to how an engine is built makes the finished one invalid, and other changes leave it alone', (t) => {
  assert.match(read('scripts/tesseract.mjs'), /createHash\('sha256'\)\.update\(readFileSync\(fileURLToPath\(import\.meta\.url\)\)\)/);

  // The media engine takes minutes, so only the lines that decide what it is count.
  const script = read('scripts/ffmpeg.mjs');
  const dir = mkdtempSync(join(tmpdir(), 'qh recipe & '));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  for (const name of ['scripts', 'packaging', 'vendor/ffmpeg', 'busy']) mkdirSync(join(dir, name), { recursive: true });
  for (const name of ['scripts/build-log.mjs', 'scripts/download.mjs', 'packaging/engines.json']) copyFileSync(join(root, name), join(dir, name));
  const run = (text, ...args) => {
    writeFileSync(join(dir, 'scripts/ffmpeg.mjs'), text);
    // A build stops at once in a folder that is in use.
    const env = { ...process.env, FF_MEDIA_WORK: join(dir, 'busy') };
    return spawnSync(process.execPath, [join(dir, 'scripts/ffmpeg.mjs'), ...args], { encoding: 'utf8', env });
  };
  const recipe = (text) => run(text, '--recipe').stdout.trim();
  assert.match(recipe(script), /^[0-9a-f]{64}$/);
  const hint = 'The build of the media engine changed: node scripts/ffmpeg.mjs --recipe > scripts/ffmpeg-recipe.txt';
  assert.equal(read('scripts/ffmpeg-recipe.txt').trim(), recipe(script), hint);

  const { media, mediaOptions } = JSON.parse(read('packaging/engines.json'));
  const digest = createHash('sha256').update(recipe(script)).update(JSON.stringify([media, mediaOptions])).digest('hex');
  const system = { win32: 'windows', darwin: 'macos', linux: 'linux' }[process.platform];
  const arch = process.platform !== 'win32' && process.arch === 'arm64' ? 'arm64' : 'x64';
  writeFileSync(join(dir, 'vendor/ffmpeg/.built'), `${system}-${arch} ${digest}`);
  const valid = (text) => {
    const done = run(text);
    assert.match(done.stdout + done.stderr, done.status === 0 ? /is ready/ : /exists already|is built on Linux/);
    return done.status === 0;
  };
  assert.equal(valid(script), true);
  const change = (from, to) => {
    assert.equal(script.split(from).length, 2, from);
    return script.replace(from, to);
  };
  for (const [from, to] of [
    ['    log.part(n);\n', "    log.part('part ' + n);\n    // Another comment.\n"],
    ['does not match its recorded digest', 'is not the recorded archive'],
    ['is ready.`', 'is ready now.`'],
  ])
    assert.equal(valid(change(from, to)), true, from);
  for (const [from, to] of [
    ["'--enable-pic',\n    '--enable-zlib',", "'--enable-zlib',"],
    ['gif png\n', 'gif png apng\n'],
    ["n === 'openh264'));", "n === 'opus'));"],
    ['You may replace both programs', 'You can replace both programs'],
  ])
    assert.equal(valid(change(from, to)), false, from);
});
