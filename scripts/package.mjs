#!/usr/bin/env node
// Builds installers for this computer: `node scripts/package.mjs [bundle,…]`.
// On a Mac, Tauri signs and notarises when the owner's keys are in the environment. See docs/signing.md.
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const pins = JSON.parse(readFileSync(join(root, 'packaging/engines.json'), 'utf8'));
const app = join(root, 'apps/desktop');
const shell = join(app, 'src-tauri');
const { platform } = process;
// Match release.yml on a Mac without an Apple certificate. The installer verifies the complete bundle.
if (platform === 'darwin' && !process.env.APPLE_SIGNING_IDENTITY && !process.env.APPLE_CERTIFICATE)
  process.env.APPLE_SIGNING_IDENTITY = '-';
const run = (file, args, cwd = root) => execFileSync(file, args, { cwd, stdio: 'inherit', shell: platform === 'win32' });
const triple = /host: (\S+)/.exec(execFileSync('rustc', ['-vV'], { encoding: 'utf8' }))[1];
const exe = platform === 'win32' ? '.exe' : '';

// HEIC uses the system's libheif on Linux and the codec of the system itself elsewhere.
const heif = (process.env.FF_HEIF ?? (platform === 'linux' ? '1' : '0')) === '1';

run('node', ['scripts/setup.mjs']);
run('node', ['scripts/tesseract.mjs']);
run('node', ['scripts/models.mjs', 'bundle', join('vendor', 'models'), 'restore', 'restore-gentle']);
run('node', ['scripts/ffmpeg.mjs']);
run('node', ['scripts/notices.mjs']);

// Build paths would otherwise reveal the builder's user name through panic messages.
const cargoHome = process.env.CARGO_HOME ?? join(homedir(), '.cargo');
process.env.RUSTFLAGS = [process.env.RUSTFLAGS, `--remap-path-prefix=${root}=/app`, `--remap-path-prefix=${cargoHome}=/cargo`]
  .filter(Boolean)
  .join(' ');
mkdirSync(join(shell, 'binaries'), { recursive: true });
copyFileSync(join(root, 'vendor/tesseract', `quirehut-tesseract${exe}`), join(shell, 'binaries', `quirehut-tesseract-${triple}${exe}`));

// Beside the application, where the bundler also signs them on a Mac.
const mediaPrograms = ['quirehut-ffmpeg', 'quirehut-ffprobe'];
for (const name of mediaPrograms) copyFileSync(join(root, 'vendor/ffmpeg', name + exe), join(shell, 'binaries', `${name}-${triple}${exe}`));

// Paths in the bundle configuration are relative to src-tauri.
const top = '../../../';
const resources = {
  [`${top}THIRD_PARTY_NOTICES.md`]: 'THIRD_PARTY_NOTICES.md',
  [`${top}NOTICE`]: 'NOTICE',
  [`${top}LICENSE`]: 'LICENSE',
  [`${top}assets/fonts/LICENSE-Liberation.txt`]: 'licences/Liberation.txt',
  [`${top}assets/fonts/LICENSE-Noto.txt`]: 'licences/Noto.txt',
  [`${top}vendor/pdfium/LICENSE`]: 'engines/LICENSE-pdfium',
  [`${top}vendor/models/u2netp.onnx`]: 'engines/u2netp.onnx',
  [`${top}vendor/models/LICENCES.txt`]: 'licences/Models.txt',
  [`${top}vendor/models/restore/realesr-general-x4v3.onnx`]: 'engines/realesr-general-x4v3.onnx',
  [`${top}vendor/models/restore-gentle/realesr-general-wdn-x4v3.onnx`]: 'engines/realesr-general-wdn-x4v3.onnx',
  [`${top}vendor/tesseract/LICENSE-tesseract`]: 'engines/LICENSE-tesseract',
  [`${top}vendor/tesseract/LICENSE-leptonica`]: 'engines/LICENSE-leptonica',
  [`${top}vendor/ffmpeg/LICENSES.txt`]: 'engines/ffmpeg/LICENSES.txt',
  [`${top}vendor/ffmpeg/BUILD.txt`]: 'engines/ffmpeg/BUILD.txt',
};
for (const id of pins.languages.split(' '))
  resources[`${top}vendor/tesseract/tessdata/${id}.traineddata`] = `engines/tessdata/${id}.traineddata`;
if (platform === 'linux') resources[`${top}vendor/pdfium/lib/libpdfium.so`] = 'engines/libpdfium.so';
if (platform === 'win32') resources[`${top}vendor/pdfium/bin/pdfium.dll`] = 'engines/pdfium.dll';
const programs = ['quirehut-worker', 'quirehut-cli', 'quirehut-tesseract', ...mediaPrograms];
const bundle = { externalBin: programs.map((n) => `binaries/${n}`), resources };
if (platform === 'darwin') bundle.macOS = { frameworks: [`${top}vendor/pdfium/lib/libpdfium.dylib`] };
if (platform === 'linux' && heif) bundle.linux = { deb: { depends: ['libheif1 (>= 1.17)'] } };
const config = (name, bundle) => {
  const at = join(shell, 'binaries', name);
  writeFileSync(at, JSON.stringify({ bundle }));
  return at;
};

// All programs are compiled together, so that shared parts are compiled once. The bundler's list of
// programs comes afterwards, because the application's build looks for them before they are made.
const { externalBin, ...early } = bundle;
const packages = ['ff-worker', 'ff-cli', 'quirehut-desktop'].flatMap((p) => ['-p', p]);
// The release check drives the installed worker. The harness stays outside the bundle.
if (process.env.CI) packages.push('-p', 'ff-harness');
const features = heif ? ['--features', 'ff-worker/heif'] : [];
run('pnpm', ['tauri', 'build', '--no-bundle', '--config', config('build.json', early), '--', '--locked', ...packages, ...features], app);
for (const name of ['quirehut-worker', 'quirehut-cli']) {
  copyFileSync(join(root, 'target/release', name + exe), join(shell, 'binaries', `${name}-${triple}${exe}`));
}

const wanted = process.argv[2] ?? { linux: 'deb,appimage', darwin: 'app,dmg', win32: 'nsis' }[platform];
const requested = wanted.split(',').map((s) => s.trim()).filter(Boolean);
// A separate dmg-only Tauri call rebuilds the app, signs every helper again and then deletes the app.
const localMac = platform === 'darwin' && !process.env.APPLE_CERTIFICATE;
if (localMac && requested.includes('dmg') && !requested.includes('app')) requested.unshift('app');
run('pnpm', ['tauri', 'bundle', '--config', config('bundle.json', bundle), '--bundles', requested.join(',')], app);
if (platform === 'win32' && requested.includes('nsis')) {
  // Build the smaller Standard installer without the embedded WebView2 runtime alongside the full offline one.
  const nsisDir = join(root, 'target/release/bundle/nsis');
  const fullStage = mkdtempSync(join(root, 'target/release/bundle/.nsis-full-'));
  const standardDir = join(root, 'target/release/bundle/nsis-standard');
  const fullFiles = readdirSync(nsisDir).filter((f) => f.endsWith('.exe'));
  if (fullFiles.length !== 1) throw new Error(`Expected one full offline Windows installer, found: ${fullFiles.join(', ')}`);
  copyFileSync(join(nsisDir, fullFiles[0]), join(fullStage, fullFiles[0]));
  try {
    const standardBundle = {
      ...bundle,
      windows: {
        webviewInstallMode: { type: 'skip' },
        nsis: { installerHooks: 'installer-standard.nsh' },
      },
    };
    run('pnpm', ['tauri', 'bundle', '--config', config('bundle-standard.json', standardBundle), '--bundles', 'nsis'], app);
    const stdFiles = readdirSync(nsisDir).filter((f) => f.endsWith('.exe'));
    if (stdFiles.length !== 1) throw new Error(`Expected one standard Windows installer, found: ${stdFiles.join(', ')}`);
    rmSync(standardDir, { recursive: true, force: true });
    mkdirSync(standardDir, { recursive: true });
    const stdName = stdFiles[0].replace(/-setup\.exe$/i, '-standard-setup.exe');
    renameSync(join(nsisDir, stdFiles[0]), join(standardDir, stdName));
    copyFileSync(join(fullStage, fullFiles[0]), join(nsisDir, fullFiles[0]));
  } finally {
    rmSync(fullStage, { recursive: true, force: true });
  }
}
if (localMac && requested.includes('app')) {
  const identity = process.env.APPLE_SIGNING_IDENTITY || '-';
  const appBundle = join(root, 'target/release/bundle/macos/QuireHut.app');
  const macosBin = join(appBundle, 'Contents/MacOS');
  const workerEntitlements = join(shell, 'entitlements-worker.plist');
  const appEntitlements = join(shell, 'entitlements.plist');
  const signArgs = (extra, target) => ['--force', '--options', 'runtime', '--sign', identity, ...extra, target];
  // Re-sign sidecars with least-privilege entitlements (Tauri applies one plist to every executable).
  run('codesign', signArgs(['--entitlements', workerEntitlements], join(macosBin, 'quirehut-worker')));
  for (const name of ['quirehut-cli', 'quirehut-tesseract', ...mediaPrograms]) {
    run('codesign', signArgs([], join(macosBin, name)));
  }
  run('codesign', signArgs(['--entitlements', appEntitlements], appBundle));
  run('codesign', ['--verify', '--deep', '--strict', appBundle]);
  if (requested.includes('dmg')) updateImage(appBundle, identity);
}
if (platform === 'darwin' && !localMac && requested.includes('dmg')) {
  repackMacDmg(process.env.APPLE_SIGNING_IDENTITY);
}
if (platform === 'linux') {
  if (requested.includes('deb')) repackDeb();
  if (requested.includes('appimage')) repackAppImage();
}

// Keep the Finder layout and licence from Tauri. Write to a shadow so the original image stays
// intact until the complete signed app is in place and the compressed replacement is ready.
function updateImage(appBundle, identity) {
  const dir = join(root, 'target/release/bundle/dmg');
  const files = readdirSync(dir).filter((file) => file.endsWith('.dmg'));
  if (files.length !== 1) throw new Error('Expected exactly one Mac disk image.');
  const image = join(dir, files[0]);
  const work = mkdtempSync(join(dir, '.repack-'));
  const shadow = join(work, 'changes');
  const mount = join(work, 'volume');
  const verifyMount = join(work, 'verify');
  const result = join(work, 'signed.dmg');
  mkdirSync(mount);
  execFileSync('hdiutil', ['attach', image, '-nobrowse', '-shadow', shadow, '-mountpoint', mount], {
    input: 'Y\n',
    env: { ...process.env, PAGER: 'cat' },
    stdio: ['pipe', 'inherit', 'inherit'],
  });
  try {
    const installed = join(mount, 'QuireHut.app');
    // There is no room in the image for two copies of the larger binaries. Only the shadow changes.
    rmSync(installed, { recursive: true });
    run('ditto', [appBundle, installed]);
    run('codesign', ['--verify', '--deep', '--strict', installed]);
    run('diff', ['-qr', appBundle, installed]);
  } finally {
    run('hdiutil', ['detach', mount]);
  }
  // ULMO (LZMA) is native since macOS 10.15 (supported on macOS 12+) and shrinks the image noticeably.
  run('hdiutil', ['convert', '-shadow', shadow, '-format', 'ULMO', '-o', result, image]);
  mkdirSync(verifyMount);
  execFileSync('hdiutil', ['attach', result, '-nobrowse', '-mountpoint', verifyMount], {
    input: 'Y\n',
    env: { ...process.env, PAGER: 'cat' },
    stdio: ['pipe', 'inherit', 'inherit'],
  });
  try {
    run('diff', ['-qr', appBundle, join(verifyMount, 'QuireHut.app')]);
  } finally {
    run('hdiutil', ['detach', verifyMount]);
  }
  if (identity !== '-') run('codesign', ['--force', '--sign', identity, result]);
  renameSync(result, image);
  rmSync(work, { recursive: true });
}

// Re-packs a notarised/CI Mac disk image with ULMO and verifies byte-for-byte equality.
function repackMacDmg(identity) {
  const dir = join(root, 'target/release/bundle/dmg');
  const files = readdirSync(dir).filter((file) => file.endsWith('.dmg'));
  if (files.length !== 1) return;
  const image = join(dir, files[0]);
  const work = mkdtempSync(join(dir, '.ulmo-'));
  const beforeMount = join(work, 'before');
  const afterMount = join(work, 'after');
  const result = join(work, 'repacked.dmg');
  try {
    run('hdiutil', ['convert', image, '-format', 'ULMO', '-o', result]);
    mkdirSync(beforeMount);
    mkdirSync(afterMount);
    execFileSync('hdiutil', ['attach', image, '-nobrowse', '-mountpoint', beforeMount], {
      input: 'Y\n',
      env: { ...process.env, PAGER: 'cat' },
      stdio: ['pipe', 'inherit', 'inherit'],
    });
    try {
      execFileSync('hdiutil', ['attach', result, '-nobrowse', '-mountpoint', afterMount], {
        input: 'Y\n',
        env: { ...process.env, PAGER: 'cat' },
        stdio: ['pipe', 'inherit', 'inherit'],
      });
      try {
        run('diff', ['-qr', beforeMount, afterMount]);
      } finally {
        run('hdiutil', ['detach', afterMount]);
      }
    } finally {
      run('hdiutil', ['detach', beforeMount]);
    }
    if (identity && identity !== '-') run('codesign', ['--force', '--sign', identity, result]);
    renameSync(result, image);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

// Re-packs Linux .deb with standard xz compression (Ubuntu 24.04 & Debian 13) and checks byte-for-byte equality.
function repackDeb() {
  const dir = join(root, 'target/release/bundle/deb');
  const files = readdirSync(dir).filter((file) => file.endsWith('.deb'));
  if (files.length !== 1) return;
  const deb = join(dir, files[0]);
  const work = mkdtempSync(join(dir, '.deb-repack-'));
  const before = join(work, 'before');
  const after = join(work, 'after');
  const repacked = join(work, 'repacked.deb');
  try {
    run('dpkg-deb', ['-R', deb, before]);
    run('dpkg-deb', ['-Zxz', '-z9', '-b', before, repacked]);
    run('dpkg-deb', ['-R', repacked, after]);
    run('diff', ['-qr', before, after]);
    const beforeSize = statSync(deb).size;
    const afterSize = statSync(repacked).size;
    if (afterSize < beforeSize) renameSync(repacked, deb);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

// Re-packs Linux AppImage squashfs with xz compression and verifies byte-for-byte equality.
function repackAppImage() {
  const dir = join(root, 'target/release/bundle/appimage');
  const files = readdirSync(dir).filter((file) => file.endsWith('.AppImage'));
  if (files.length !== 1) return;
  const appImage = join(dir, files[0]);
  const raw = readFileSync(appImage);
  const offset = raw.indexOf(Buffer.from('hsqs'));
  if (offset <= 0) return;
  const work = mkdtempSync(join(dir, '.appimage-repack-'));
  const before = join(work, 'before');
  const after = join(work, 'after');
  const sqfs = join(work, 'repacked.sqfs');
  const repacked = join(work, 'repacked.AppImage');
  try {
    run('unsquashfs', ['-o', String(offset), '-d', before, appImage]);
    run('mksquashfs', [before, sqfs, '-comp', 'xz', '-b', '1048576', '-noappend', '-quiet']);
    const runtime = raw.subarray(0, offset);
    const body = readFileSync(sqfs);
    if (runtime.length + body.length >= raw.length) return;
    writeFileSync(repacked, Buffer.concat([runtime, body]), { mode: 0o755 });
    run('unsquashfs', ['-o', String(offset), '-d', after, repacked]);
    run('diff', ['-qr', before, after]);
    renameSync(repacked, appImage);
  } catch {
    // Keep the original AppImage if squashfs-tools are unavailable.
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}
