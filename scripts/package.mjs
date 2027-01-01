#!/usr/bin/env node
// Builds installers for this computer: `node scripts/package.mjs [--trial] [bundle,…]`.
// --trial builds sooner, to look at the installed application here. It has a name, a place for its data and a build
// folder of its own, does not look for updates and opens no files by default. Its programs are larger and slower.
// It shares two things with the real one: starting at login, and the folder that `quirehut-cli mail` uses by itself.
// On Linux both packages own the same commands in /usr/bin, so a trial cannot be installed beside the real one.
// On a Mac, Tauri signs and notarises when the owner's keys are in the environment. See docs/signing.md.
import { duplicateLibraries } from './size-guard.mjs';
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import {
  copyFileSync,
  createReadStream,
  createWriteStream,
  existsSync,
  mkdirSync,
  mkdtempSync,
  openAsBlob,
  readdirSync,
  readFileSync,
  renameSync,
  rmSync,
  statSync,
  symlinkSync,
  unlinkSync,
  writeFileSync,
} from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { pipeline } from 'node:stream/promises';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const options = import.meta.main ? process.argv.slice(2) : [];
const trial = options[0] === '--trial' && !!options.shift();
// Nothing that signs, collects or publishes looks in the folder of a trial.
const built = join(root, trial ? 'target/trial/release' : 'target/release');
const product = trial ? 'QuireHut Trial' : 'QuireHut';
// Without a shell, which would read the spaces and signs in the name of a folder as its own.
const run = (file, args, cwd = root) => execFileSync(file, args, { cwd, stdio: 'inherit' });
const wait = (ms) => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);

/**
 * Starts a program that makes or opens a disk image. macOS can still look into files that were just written, and then
 * they are busy for a moment. Waits for that only. Any other failure counts at once.
 */
export function diskImage(file, args, options = {}, pause = wait) {
  for (let left = 12; ; left--) {
    const { error, status, stderr } = spawnSync(file, args, {
      cwd: root,
      stdio: ['pipe', 'inherit', 'pipe'],
      encoding: 'utf8',
      maxBuffer: Infinity,
      ...options,
    });
    if (error) throw error;
    process.stderr.write(stderr);
    if (status === 0) return;
    if (!left || !/Resource (?:temporarily unavailable|busy)/.test(stderr)) throw new Error(`${file} ${args[0]} failed.`);
    pause(5000);
  }
}

/** The disk of a mounted HFS+ image, such as /dev/disk5 for the volume /dev/disk5s1. The folder when nobody knows. */
function diskOf(mount) {
  try {
    return /^(\/dev\/disk\d+)(?:s\d+)*\s/m.exec(execFileSync('df', ['-P', mount], { encoding: 'utf8' }))[1];
  } catch {
    return mount;
  }
}

/** Ejects a disk image. macOS can look into a new one for a moment and refuses until it is done. */
export function detach(
  mount,
  call = run,
  pause = wait,
  disk = diskOf(mount),
  attached = existsSync,
) {
  // A missing folder alone proves nothing about the disk.
  const gone = () => disk !== mount && !attached(disk);
  for (let left = 12, at = mount; ; left--) {
    try {
      return call('hdiutil', ['detach', at]);
    } catch (error) {
      if (gone()) return;
      // Another reason stays the same, however often it is tried. Never forced, because changes could be lost.
      if (error.status !== 16 || !left) throw error;
      pause(5000);
      // A refused disk can have lost its volume already, and then the folder leads nowhere.
      if (gone()) return;
      at = disk;
    }
  }
}

// These records contain only simple names and flags. A repeated key must not hide a trial feature.
function checkRecord(text, expected, message) {
  const record = JSON.parse(text);
  assert.deepEqual(record, expected, message);
  assert.equal(text.replace(/[ \t\r\n]/g, ''), JSON.stringify(record), message);
  return record;
}

/** The Browser mode that packaging/browser.json approves for this system: off, reader or live. */
export function browserMode() {
  const os = { linux: 'linux', darwin: 'macos', win32: 'windows' }[process.platform];
  assert.ok(os, 'No Browser release policy for this system');
  const raw = readFileSync(join(root, 'packaging/browser.json'), 'utf8');
  const manifest = JSON.parse(raw);
  const message = 'Browser has no approved release mode except off, reader or live';
  assert.deepEqual(Object.keys(manifest), ['linux', 'macos', 'windows'], message);
  assert.equal(raw.replace(/[ \t\r\n]/g, ''), JSON.stringify(manifest), message);
  for (const mode of Object.values(manifest)) assert.ok(['off', 'reader', 'live'].includes(mode), message);
  return { os, mode: manifest[os] };
}

/** Check the executable itself, not the features we asked Cargo to build. */
export function checkBrowserBuild(executable) {
  const { os, mode } = browserMode();
  // Pass no signing credentials. The portable Linux runtime needs to work without FUSE.
  const { PATH, SystemRoot, TEMP, TMP, TMPDIR } = process.env;
  const report = execFileSync(executable, ['--browser-build-info'], {
    env: { PATH, SystemRoot, TEMP, TMP, TMPDIR, APPIMAGE_EXTRACT_AND_RUN: '1' },
    stdio: ['ignore', 'pipe', 'pipe'],
    windowsHide: true,
    encoding: 'utf8',
    timeout: 30000,
    killSignal: 'SIGKILL',
    maxBuffer: 4096,
  });
  checkRecord(
    report,
    {
      os,
      mode,
      features: { 'browser-reader': mode !== 'off', 'browser-fixtures': false, 'project-preview': mode === 'live' },
    },
    `Unexpected Browser build in ${executable}`,
  );
}

if (import.meta.main) {
  if (trial) {
    if (process.env.CI) throw new Error('A trial installer is only for the computer that built it.');
    // Only a .deb gets its engines in the folder where the programs of a trial look.
    if (process.platform === 'linux' && /appimage|rpm/.test(options[0])) throw new Error('A trial for Linux is a .deb.');
    // Cargo reads these in place of the release profile in Cargo.toml, which stays as it is for real installers.
    Object.assign(process.env, {
      CARGO_TARGET_DIR: join(root, 'target/trial'),
      CARGO_PROFILE_RELEASE_LTO: 'off',
      CARGO_PROFILE_RELEASE_CODEGEN_UNITS: '16',
      CARGO_PROFILE_RELEASE_OPT_LEVEL: '1',
      CARGO_PROFILE_RELEASE_INCREMENTAL: 'true',
    });
  }
  const pins = JSON.parse(readFileSync(join(root, 'packaging/engines.json'), 'utf8'));
  const app = join(root, 'apps/desktop');
  const shell = join(app, 'src-tauri');
  const { platform } = process;
  // Match release.yml on a Mac without an Apple certificate. The installer verifies the complete bundle.
  if (platform === 'darwin' && !process.env.APPLE_SIGNING_IDENTITY && !process.env.APPLE_CERTIFICATE)
    process.env.APPLE_SIGNING_IDENTITY = '-';
  const node = (...args) => run(process.execPath, args);
  // The program itself, as Windows can only start the shims of pnpm through a shell.
  const tauri = join(app, 'node_modules/@tauri-apps/cli/tauri.js');
  const triple = /host: (\S+)/.exec(execFileSync('rustc', ['-vV'], { encoding: 'utf8' }))[1];
  const exe = platform === 'win32' ? '.exe' : '';

  // HEIC uses the system's libheif on Linux and the codec of the system itself elsewhere.
  const heif = (process.env.FF_HEIF ?? (platform === 'linux' ? '1' : '0')) === '1';
  // Read before hours of building, so that a manifest without an approved mode stops at once.
  const live = browserMode().mode === 'live';

  node('scripts/setup.mjs');
  node('scripts/tesseract.mjs');
  node('scripts/models.mjs', 'bundle', join('vendor', 'models'), 'restore', 'restore-gentle');
  node('scripts/ffmpeg.mjs');
  node('scripts/notices.mjs');

  // Build paths would otherwise reveal the builder's user name through panic messages.
  const cargoHome = process.env.CARGO_HOME ?? join(homedir(), '.cargo');
  // The encoded form, since the plain one is cut at every space in a path.
  const given = process.env.CARGO_ENCODED_RUSTFLAGS?.split('\x1f') ?? process.env.RUSTFLAGS?.split(/\s+/) ?? [];
  process.env.CARGO_ENCODED_RUSTFLAGS = [...given, `--remap-path-prefix=${root}=/app`, `--remap-path-prefix=${cargoHome}=/cargo`]
    .filter(Boolean)
    .join('\x1f');
  delete process.env.RUSTFLAGS;
  mkdirSync(join(shell, 'binaries'), { recursive: true });
  copyFileSync(
    join(root, 'vendor/tesseract', `quirehut-tesseract${exe}`),
    join(shell, 'binaries', `quirehut-tesseract-${triple}${exe}`),
  );

  // Beside the application, where the bundler also signs them on a Mac.
  const mediaPrograms = ['quirehut-ffmpeg', 'quirehut-ffprobe'];
  for (const name of mediaPrograms)
    copyFileSync(join(root, 'vendor/ffmpeg', name + exe), join(shell, 'binaries', `${name}-${triple}${exe}`));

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
  const depends = [
    ...(heif ? ['libheif1 (>= 1.17)'] : []),
    // Websites open only inside the sandbox of WebKitGTK, which starts these two from /usr/bin.
    ...(live ? ['bubblewrap', 'xdg-dbus-proxy'] : []),
  ];
  if (platform === 'linux' && depends.length) bundle.linux = { deb: { depends } };
  if (platform === 'linux' && trial) {
    // The bundler names the folder after the product, and the programs look for their engines in the one of the real name.
    const files = {};
    for (const [from, to] of Object.entries(resources)) {
      files[`/usr/lib/QuireHut/${to}`] = from;
      delete resources[from];
    }
    bundle.linux = { deb: { ...bundle.linux?.deb, files } };
  }
  const config = (name, bundle) => {
    const at = join(shell, 'binaries', name);
    const own = {
      productName: product,
      identifier: 'studio.foliofern.desktop.trial',
      plugins: { updater: { endpoints: [] } },
    };
    // The hooks of the Windows installer would take "Open with" from the real application, and remove its older version.
    const apart = { fileAssociations: null, windows: { nsis: { installerHooks: null } } };
    writeFileSync(at, JSON.stringify(trial ? { ...own, bundle: { ...bundle, ...apart } } : { bundle }));
    return at;
  };

  // All programs are compiled together, so that shared parts are compiled once. The bundler's list of
  // programs comes afterwards, because the application's build looks for them before they are made.
  const { externalBin, ...early } = bundle;
  const packages = ['ff-worker', 'ff-cli', 'quirehut-desktop'].flatMap((p) => ['-p', p]);
  // The release check drives the installed worker. The harness stays outside the bundle.
  if (process.env.CI) packages.push('-p', 'ff-harness');
  // build.rs refuses a release whose features differ from the manifest.
  const wantedFeatures = [...(heif ? ['ff-worker/heif'] : []), ...(live ? ['quirehut-desktop/project-preview'] : [])];
  const features = wantedFeatures.length ? ['--features', wantedFeatures.join(',')] : [];
  run(process.execPath, [tauri, 'build', '--no-bundle', '--config', config('build.json', early), '--', '--locked', ...packages, ...features], app);
  for (const name of ['quirehut-worker', 'quirehut-cli']) {
    copyFileSync(join(built, name + exe), join(shell, 'binaries', `${name}-${triple}${exe}`));
  }

  function bundleApp(name, options, formats) {
    checkBrowserBuild(join(built, `QuireHut${exe}`));
    const args = [tauri, 'bundle', '--config', config(name, options), '--bundles', formats];
    const image = platform === 'darwin' && formats.includes('dmg');
    // Only for a Mac. Elsewhere Tauri writes the kind of package into the program, and a failure would leave it there.
    const bundle = () => (image ? diskImage(process.execPath, args, { cwd: app }) : run(process.execPath, args, app));
    if (image && root.includes(' ')) withoutSpaces(bundle);
    else bundle();
  }

  const usual = trial
    ? { linux: 'deb', darwin: 'app', win32: 'nsis' }
    : { linux: 'deb,appimage', darwin: 'app,dmg', win32: 'nsis' };
  const wanted = options[0] ?? usual[platform];
  const requested = wanted
    .split(',')
    .map((s) => s.trim())
    .filter(Boolean);
  // A separate dmg-only Tauri call rebuilds the app, signs every helper again and then deletes the app.
  const localMac = platform === 'darwin' && !process.env.APPLE_CERTIFICATE;
  if (localMac && requested.includes('dmg') && !requested.includes('app')) requested.unshift('app');
  // A trial needs no licence window and no layout in the Finder.
  const quickImage = trial && localMac && requested.includes('dmg');
  bundleApp('bundle.json', bundle, requested.filter((format) => format !== 'dmg' || !quickImage).join(','));
  if (platform === 'win32' && requested.includes('nsis') && !trial) {
    // Build the smaller Standard installer without the embedded WebView2 runtime alongside the full offline one.
    standardInstaller(join(built, 'bundle'), () => {
      const standardBundle = {
        ...bundle,
        windows: {
          webviewInstallMode: { type: 'skip' },
          nsis: { installerHooks: 'installer-standard.nsh' },
        },
      };
      bundleApp('bundle-standard.json', standardBundle, 'nsis');
    });
  }
  if (localMac && requested.includes('app')) {
    const identity = process.env.APPLE_SIGNING_IDENTITY || '-';
    const appBundle = join(built, `bundle/macos/${product}.app`);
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
    if (quickImage) trialImage(appBundle);
    else if (requested.includes('dmg')) updateImage(appBundle, identity);
  }
  // Leave any image that Tauri already signed and notarised intact.
  if (platform === 'linux' && !trial) {
    if (requested.includes('deb')) repackDeb();
    if (requested.includes('appimage')) await repackAppImage();
  }
  if (trial) console.log(`A trial, only for this computer: ${join(built, 'bundle')}`);
}

// Both installer builds write the same file. Move the first one aside on this disk and restore it even if the second fails.
export function standardInstaller(dir, build) {
  const nsis = join(dir, 'nsis');
  const standard = join(dir, 'nsis-standard');
  const installer = (kind) => {
    const files = readdirSync(nsis).filter((f) => f.endsWith('.exe'));
    if (files.length !== 1) throw new Error(`Expected one ${kind} Windows installer, found: ${files.join(', ')}`);
    return files[0];
  };
  const full = installer('full offline');
  const stage = mkdtempSync(join(dir, '.nsis-full-'));
  renameSync(join(nsis, full), join(stage, full));
  try {
    build();
    const name = installer('standard');
    rmSync(standard, { recursive: true, force: true });
    mkdirSync(standard);
    renameSync(join(nsis, name), join(standard, name.replace(/-setup\.exe$/i, '-standard-setup.exe')));
  } finally {
    mkdirSync(nsis, { recursive: true });
    renameSync(join(stage, full), join(nsis, full));
    rmSync(stage, { recursive: true });
  }
}

// The script that Tauri writes for a disk image cuts its own path at a space. It gets a link to the same folder instead.
function withoutSpaces(bundle) {
  const work = mkdtempSync(join(tmpdir(), 'quirehut-dmg-'));
  const link = join(work, 'target');
  const before = process.env.CARGO_TARGET_DIR;
  symlinkSync(before ?? join(root, 'target'), link);
  process.env.CARGO_TARGET_DIR = link;
  try {
    bundle();
  } finally {
    if (before === undefined) delete process.env.CARGO_TARGET_DIR;
    else process.env.CARGO_TARGET_DIR = before;
    // Only the link, never what it leads to.
    unlinkSync(link);
    rmSync(work, { recursive: true });
  }
}

function trialImage(appBundle) {
  const dir = join(built, 'bundle/dmg');
  mkdirSync(dir, { recursive: true });
  const work = mkdtempSync(join(dir, '.trial-'));
  run('cp', ['-cR', appBundle, work]);
  diskImage('hdiutil', ['create', '-ov', '-volname', product, '-srcfolder', work, '-fs', 'HFS+', '-format', 'ULFO', join(dir, `${product}.dmg`)]);
  rmSync(work, { recursive: true });
}

// Keep the Finder layout and licence from Tauri. Write to a shadow so the original image stays
// intact until the complete signed app is in place and the compressed replacement is ready.
function updateImage(appBundle, identity) {
  const dir = join(built, 'bundle/dmg');
  const files = readdirSync(dir).filter((file) => file.endsWith('.dmg'));
  if (files.length !== 1) throw new Error('Expected exactly one Mac disk image.');
  const image = join(dir, files[0]);
  const work = mkdtempSync(join(dir, '.repack-'));
  const shadow = join(work, 'changes');
  // macOS mounts nothing in a folder on an external disk.
  const mounts = mkdtempSync(join(tmpdir(), 'quirehut-mount-'));
  const mount = join(mounts, 'volume');
  const verifyMount = join(mounts, 'verify');
  const result = join(work, 'signed.dmg');
  mkdirSync(mount);
  diskImage('hdiutil', ['attach', image, '-nobrowse', '-shadow', shadow, '-mountpoint', mount], {
    input: 'Y\n',
    env: { ...process.env, PAGER: 'cat' },
  });
  try {
    const installed = join(mount, `${product}.app`);
    // There is no room in the image for two copies of the larger binaries. Only the shadow changes.
    rmSync(installed, { recursive: true });
    run('ditto', [appBundle, installed]);
    run('codesign', ['--verify', '--deep', '--strict', installed]);
    run('diff', ['-qr', appBundle, installed]);
  } finally {
    detach(mount);
  }
  // ULMO (LZMA) is native since macOS 10.15 (supported on macOS 12+) and shrinks the image noticeably.
  diskImage('hdiutil', ['convert', '-shadow', shadow, '-format', 'ULMO', '-ov', '-o', result, image]);
  mkdirSync(verifyMount);
  diskImage('hdiutil', ['attach', result, '-nobrowse', '-mountpoint', verifyMount], {
    input: 'Y\n',
    env: { ...process.env, PAGER: 'cat' },
  });
  try {
    run('diff', ['-qr', appBundle, join(verifyMount, `${product}.app`)]);
  } finally {
    detach(verifyMount);
  }
  if (identity !== '-') run('codesign', ['--force', '--sign', identity, result]);
  renameSync(result, image);
  rmSync(work, { recursive: true });
  rmSync(mounts, { recursive: true });
}

// Re-packs Linux .deb with standard xz compression (Ubuntu 24.04 & Debian 13) and checks byte-for-byte equality.
function repackDeb() {
  const dir = join(built, 'bundle/deb');
  const files = readdirSync(dir).filter((file) => file.endsWith('.deb'));
  if (files.length !== 1) return;
  const deb = join(dir, files[0]);
  const work = mkdtempSync(join(dir, '.deb-repack-'));
  const before = join(work, 'before');
  const after = join(work, 'after');
  const repacked = join(work, 'repacked.deb');
  try {
    run('dpkg-deb', ['-R', deb, before]);
    run('dpkg-deb', ['-Zxz', '-z9', '--root-owner-group', '-b', before, repacked]);
    run('dpkg-deb', ['-R', repacked, after]);
    run('diff', ['-qr', '--no-dereference', before, after]);
    const beforeSize = statSync(deb).size;
    const afterSize = statSync(repacked).size;
    if (afterSize < beforeSize) renameSync(repacked, deb);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

// Read the magic bytes at the runtime's offset. The runtime itself can contain the same bytes.
export async function appImageRuntime(appImage, offset) {
  const raw = await openAsBlob(appImage);
  if (!Number.isSafeInteger(offset) || offset <= 0 || (await raw.slice(offset, offset + 4).text()) !== 'hsqs')
    throw new Error('Cannot locate the AppImage filesystem.');
  return async (sqfs, repacked) => {
    if (offset + statSync(sqfs).size >= raw.size) return false;
    // Neither filesystem needs to fit in memory.
    async function* content() {
      yield* createReadStream(appImage, { end: offset - 1 });
      yield* createReadStream(sqfs, { highWaterMark: 1024 * 1024 });
    }
    await pipeline(content(), createWriteStream(repacked, { mode: 0o755, flags: 'wx' }));
    return true;
  };
}

// Re-packs the Linux AppImage with stronger zstd compression and checks byte-for-byte equality.
// Its own runtime reads only zlib and zstd. With xz the application would not start.
async function repackAppImage() {
  const dir = join(built, 'bundle/appimage');
  const files = readdirSync(dir).filter((file) => file.endsWith('.AppImage'));
  if (files.length !== 1) return;
  const appImage = join(dir, files[0]);
  const offset = Number(execFileSync(appImage, ['--appimage-offset'], { encoding: 'utf8' }).trim());
  const assemble = await appImageRuntime(appImage, offset);
  const work = mkdtempSync(join(dir, '.appimage-repack-'));
  const before = join(work, 'before');
  const after = join(work, 'after');
  const sqfs = join(work, 'repacked.sqfs');
  const repacked = join(work, 'repacked.AppImage');
  try {
    run('unsquashfs', ['-o', String(offset), '-d', before, appImage]);
    // SquashFS shares duplicate blocks. Keep loader paths intact and report
    // extra copies in the unpacked filesystem for the packaging review.
    const copies = await duplicateLibraries(before);
    if (copies.length) console.warn('Repeated AppImage libraries', copies);
    run('mksquashfs', [before, sqfs, '-comp', 'zstd', '-Xcompression-level', '22', '-b', '1048576', '-all-root', '-noappend', '-quiet']);
    if (!(await assemble(sqfs, repacked))) return;
    // The file unpacks itself, as it does on a computer without FUSE. That proves its runtime can read it.
    execFileSync(repacked, ['--appimage-extract'], { cwd: work, stdio: ['ignore', 'ignore', 'inherit'] });
    renameSync(join(work, 'squashfs-root'), after);
    run('diff', ['-qr', '--no-dereference', before, after]);
    renameSync(repacked, appImage);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}
