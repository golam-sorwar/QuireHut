import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { appImageRuntime, detach, diskImage, standardInstaller } from '../../scripts/package.mjs';

const root = fileURLToPath(new URL('../../', import.meta.url));

test('standard Windows installer checks WebView2 offline without downloading and shares hooks', () => {
  const std = readFileSync(join(root, 'apps/desktop/src-tauri/installer-standard.nsh'), 'utf8');
  const full = readFileSync(join(root, 'apps/desktop/src-tauri/installer.nsh'), 'utf8');
  const common = readFileSync(join(root, 'apps/desktop/src-tauri/installer-common.nsh'), 'utf8');

  for (const hooks of [std, full]) assert.match(hooks, /!include "\$\{TAURIDIR\}\\installer-common\.nsh"/);
  // Tauri creates the destination before PREINSTALL. Interactive and silent
  // checks both have to run earlier, including on an upgrade.
  assert.match(std, /!define MUI_CUSTOMFUNCTION_GUIINIT CheckQuireHutRuntime/);
  assert.match(std, /Section -CheckRuntime\s+Call CheckQuireHutRuntime\s+SectionEnd/);
  assert.match(std, /Function CheckQuireHutRuntime[\s\S]+SetErrorLevel 2[\s\S]+FunctionEnd\s+!macro NSIS_HOOK_PREINSTALL/);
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

test('packaging and collection scripts produce both Windows installers with stable names', (t) => {
  const pkg = readFileSync(join(root, 'scripts/package.mjs'), 'utf8');
  const collect = readFileSync(join(root, 'scripts/collect.mjs'), 'utf8');
  assert.match(pkg, /webviewInstallMode:\s*\{\s*type:\s*'skip'\s*\}/);
  assert.match(pkg, /installer-standard\.nsh/);
  assert.match(collect, /nsis:\s*'-setup\.exe'/);
  assert.match(collect, /'nsis-standard':\s*'-standard-setup\.exe'/);
  const dir = mkdtempSync(join(tmpdir(), 'qh-nsis-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const full = join(dir, 'nsis', 'app-setup.exe');
  mkdirSync(dirname(full));
  writeFileSync(full, 'offline');
  const build = () => {
    assert.equal(existsSync(full), false);
    writeFileSync(full, 'standard');
  };
  standardInstaller(dir, build);
  assert.equal(readFileSync(full, 'utf8'), 'offline');
  assert.equal(readFileSync(join(dir, 'nsis-standard', 'app-standard-setup.exe'), 'utf8'), 'standard');
  assert.throws(() => standardInstaller(dir, () => {
    build();
    throw new Error('incomplete');
  }), /incomplete/);
  assert.equal(readFileSync(full, 'utf8'), 'offline');
  assert.throws(() => standardInstaller(dir, () => {}), /Expected one standard/);
  assert.equal(readFileSync(full, 'utf8'), 'offline');
  assert.deepEqual(readdirSync(dir).sort(), ['nsis', 'nsis-standard']);
});

test('the Windows trial checks the standard upgrade before installing the full edition', () => {
  const script = readFileSync(join(root, 'scripts/try-package.mjs'), 'utf8');
  const standard = script.indexOf("run(file('-standard-setup.exe')");
  const full = script.indexOf("run(file('-setup.exe')", standard);
  assert.ok(standard >= 0 && full > standard);
  const upgrade = script.slice(standard, full);
  assert.match(upgrade, /execFileSync\(cli, \['--version'\]/);
  assert.match(upgrade, /checkProfile\(kept, settings\(\), visits, history\(\)\)/);
  assert.match(script.slice(full), /assert\.deepEqual\(installedPrograms\(\), standardPrograms/);
});

test('updater manifest uses the standard Windows installer and verifies signed version metadata', () => {
  const { version } = JSON.parse(readFileSync(join(root, 'apps/desktop/package.json'), 'utf8'));
  const dir = mkdtempSync(join(tmpdir(), 'qh-updates-'));
  try {
    const assets = [
      'QuireHut-macos-apple-silicon.app.tar.gz',
      'QuireHut-macos-intel.app.tar.gz',
      'QuireHut-windows-x64-setup.exe',
      'QuireHut-windows-x64-standard-setup.exe',
      'QuireHut-linux-x64.AppImage',
      'QuireHut-linux-x64.deb',
    ];
    const sig = Buffer.from(`untrusted comment\nAAAA\ntrusted comment: timestamp:1\tversion:${version}\tfile:test\nBBBB\n`).toString('base64');
    for (const name of assets) {
      writeFileSync(join(dir, name), 'payload');
      writeFileSync(join(dir, `${name}.sig`), sig);
    }
    execFileSync('node', [join(root, 'scripts/updates.mjs'), dir], { cwd: root });
    const feed = JSON.parse(readFileSync(join(dir, 'latest.json'), 'utf8'));
    assert.equal(feed.version, version);
    assert.match(feed.platforms['windows-x86_64'].url, /QuireHut-windows-x64-setup\.exe$/);
    assert.match(feed.platforms['windows-x86_64-standard'].url, /QuireHut-windows-x64-standard-setup\.exe$/);
    const meta = join(dir, 'assets.json');
    for (const name of ['macos-intel.dmg', 'macos-apple-silicon.dmg', 'linux-x64-setup.tar.gz'])
      writeFileSync(join(dir, 'QuireHut-' + name), 'fixture');
    execFileSync('node', [join(root, 'scripts/release-meta.mjs'), '--dir', dir, '--version', version, '--out', meta]);
    const offered = JSON.parse(readFileSync(meta)).assets;
    assert.equal(offered['QuireHut-windows-x64-setup.exe'].bytes, 7);
    // The smaller installer is only for updates.
    assert.equal(offered['QuireHut-windows-x64-standard-setup.exe'], undefined);
    // Reject mismatched version comment.
    const wrong = Buffer.from('untrusted comment\nAAAA\ntrusted comment: version:0.0.0\nBBBB\n').toString('base64');
    writeFileSync(join(dir, 'QuireHut-windows-x64-standard-setup.exe.sig'), wrong);
    assert.throws(() => execFileSync('node', [join(root, 'scripts/updates.mjs'), dir], { cwd: root, stdio: 'pipe' }));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('a smaller AppImage keeps the exact runtime and refuses an invalid filesystem offset', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'qh-appimage-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const [image, body, result] = ['image', 'body', 'result'].map((name) => join(dir, name));
  const runtime = Buffer.from('ELF\0hsqs\xff', 'latin1');
  const original = Buffer.from('hsqs larger filesystem');
  writeFileSync(image, Buffer.concat([runtime, original]));
  for (const offset of [-1, 0, 1, 2.5, 800]) await assert.rejects(appImageRuntime(image, offset), /Cannot locate/);
  const assemble = await appImageRuntime(image, runtime.length);
  writeFileSync(body, original);
  assert.equal(await assemble(body, result), false);
  assert.equal(existsSync(result), false);
  const smaller = Buffer.from('hsqs\0small');
  writeFileSync(body, smaller);
  assert.equal(await assemble(body, result), true);
  assert.deepEqual(readFileSync(result), Buffer.concat([runtime, smaller]));
  assert.deepEqual(readFileSync(image), Buffer.concat([runtime, original]));
});

test('stronger Linux and Mac repacking preserves contents byte for byte', () => {
  const pkg = readFileSync(join(root, 'scripts/package.mjs'), 'utf8');
  assert.match(pkg, /-format', 'ULMO'/);
  assert.match(pkg, /'-Zxz', '-z9'/);
  assert.match(pkg, /'--root-owner-group'/);
  assert.match(pkg, /'--appimage-offset'/);
  assert.match(pkg, /'-all-root'/);
  assert.equal(pkg.match(/'--no-dereference'/g)?.length, 2);
  assert.doesNotMatch(pkg, /repackMacDmg\(process.env.APPLE_SIGNING_IDENTITY\)/);
  // The runtime inside an AppImage can't read xz, so the new file has to unpack itself.
  assert.match(pkg, /'-comp', 'zstd'/);
  assert.match(pkg, /execFileSync\(repacked, \['--appimage-extract'\]/);
  assert.match(pkg, /diff', \['-qr'/);

  if (process.platform === 'darwin') {
    const work = mkdtempSync(join(tmpdir(), 'qh-ulmo-test-'));
    try {
      const src = join(work, 'src');
      mkdirSync(src);
      // Repetitive text compresses significantly better with ULMO (LZMA) than UDZO (zlib).
      writeFileSync(join(src, 'sample.txt'), 'QuireHut offline document engine\n'.repeat(120_000));
      const udzo = join(work, 'udzo.dmg');
      const ulmo = join(work, 'ulmo.dmg');
      diskImage('hdiutil', ['create', '-srcfolder', src, '-fs', 'HFS+', '-format', 'UDZO', '-ov', udzo]);
      diskImage('hdiutil', ['convert', udzo, '-format', 'ULMO', '-ov', '-o', ulmo]);
      assert.ok(statSync(ulmo).size < statSync(udzo).size, 'ULMO should be smaller than UDZO');
      const mount = join(work, 'mount');
      mkdirSync(mount);
      diskImage('hdiutil', ['attach', ulmo, '-nobrowse', '-mountpoint', mount]);
      try {
        execFileSync('diff', ['-q', join(src, 'sample.txt'), join(mount, 'sample.txt')], { stdio: 'pipe' });
      } finally {
        // A busy disk refuses after its volume is gone. The next try still has to eject it.
        let refused = false;
        const call = (file, args) => {
          if (refused) return execFileSync(file, args, { stdio: 'pipe' });
          try {
            execFileSync('diskutil', ['unmount', realpathSync(mount)], { stdio: 'pipe' });
            refused = true;
          } catch {
            // macOS still looks into the image. The next try unmounts it.
          }
          throw Object.assign(new Error('busy'), { status: 16 });
        };
        detach(mount, call);
        assert.ok(!execFileSync('hdiutil', ['info'], { encoding: 'utf8' }).includes(ulmo), 'the image is still attached');
      }
    } finally {
      rmSync(work, { recursive: true, force: true });
    }
  }
});

test('a disk image that macOS still holds is made a moment later, and other failures stop at once', () => {
  const work = mkdtempSync(join(tmpdir(), 'qh-busy-'));
  try {
    const tries = (name, refusals, reason) => {
      const count = join(work, name);
      const program = `const fs = require('node:fs');
        fs.appendFileSync(process.argv[1], '.');
        if (fs.readFileSync(process.argv[1]).length <= ${refusals}) { console.error(${JSON.stringify(reason)}); process.exitCode = 1; }`;
      let failed = false;
      try {
        diskImage(process.execPath, ['-e', program, count], {}, () => {});
      } catch {
        failed = true;
      }
      return [readFileSync(count, 'utf8').length, failed];
    };
    // The bundler passes on the reason of hdiutil inside its own message.
    const busy = 'failed to bundle project: error running bundle_dmg.sh: `hdiutil: create failed - Resource busy`';
    assert.deepEqual(tries('soon', 2, busy), [3, false]);
    assert.deepEqual(tries('again', 1, 'hdiutil: convert failed - Resource temporarily unavailable'), [2, false]);
    assert.deepEqual(tries('never', 99, busy), [13, true]);
    assert.deepEqual(tries('full', 99, 'hdiutil: create failed - No space left on device'), [1, true]);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
});

test('packaging works in a folder with spaces and signs that a shell would read', () => {
  const work = mkdtempSync(join(tmpdir(), 'qh package & (test) %PATH% '));
  try {
    const exe = process.platform === 'win32' ? '.exe' : '';
    const put = (file, text = '') => {
      mkdirSync(dirname(join(work, file)), { recursive: true });
      writeFileSync(join(work, file), text);
    };
    mkdirSync(join(work, 'scripts'), { recursive: true });
    copyFileSync(join(root, 'scripts/package.mjs'), join(work, 'scripts/package.mjs'));
    copyFileSync(join(root, 'scripts/size-guard.mjs'), join(work, 'scripts/size-guard.mjs'));
    put('packaging/engines.json', JSON.stringify({ languages: 'eng' }));
    put('packaging/browser.json', JSON.stringify({ linux: 'reader', macos: 'reader', windows: 'reader' }));
    // Stand-ins record how they were started.
    const note = (name) => `require('node:fs').appendFileSync(${JSON.stringify(join(work, 'calls.txt'))}, JSON.stringify({ name: '${name}', args: process.argv.slice(2), cwd: process.cwd(), flags: process.env.CARGO_ENCODED_RUSTFLAGS, plain: process.env.RUSTFLAGS, target: process.env.CARGO_TARGET_DIR, lto: process.env.CARGO_PROFILE_RELEASE_LTO }) + '\\n');\n`;
    for (const name of ['setup', 'tesseract', 'models', 'ffmpeg', 'notices'])
      put(`scripts/${name}.mjs`, `import { createRequire } from 'node:module';\nconst require = createRequire(import.meta.url);\n${note(name)}`);
    put('apps/desktop/node_modules/@tauri-apps/cli/tauri.js', note('tauri'));
    put('apps/desktop/src-tauri/tauri.conf.json', '{}');
    put(`vendor/tesseract/quirehut-tesseract${exe}`);
    for (const name of ['ffmpeg', 'ffprobe']) put(`vendor/ffmpeg/quirehut-${name}${exe}`);
    for (const at of ['release', 'trial/release']) for (const name of ['worker', 'cli']) put(`target/${at}/quirehut-${name}${exe}`);
    const report = {
      os: { linux: 'linux', darwin: 'macos', win32: 'windows' }[process.platform],
      mode: 'reader',
      features: { 'browser-reader': true, 'browser-fixtures': false, 'project-preview': false },
    };
    for (const at of ['release', 'trial/release']) put(`target/${at}/QuireHut${exe}.cjs`, `${note('desktop')}console.log(JSON.stringify(${JSON.stringify(report)}));`);
    // Windows cannot run a script as an .exe. Use Node for just the desktop stand-in on every system.
    put('desktop.cjs', `
      const child = require('node:child_process');
      const run = child.execFileSync;
      const desktops = ['release', 'trial/release'].map((at) => require('node:path').join(__dirname, 'target', at, 'QuireHut${exe}'));
      child.execFileSync = (file, args, options) => desktops.includes(file)
        ? run(process.execPath, [file + '.cjs', ...args], options)
        : run(file, args, options);
      require('node:module').syncBuiltinESMExports();
    `);

    // A package format that needs no work of its own afterwards, on every system.
    const pack = (args, env) =>
      execFileSync(process.execPath, ['--require', join(work, 'desktop.cjs'), join(work, 'scripts/package.mjs'), ...args], {
        env: { ...process.env, CARGO_ENCODED_RUSTFLAGS: undefined, RUSTFLAGS: '--cfg extra', CARGO_TARGET_DIR: undefined, ...env },
        stdio: 'pipe',
      });
    pack(['none & such']);
    const calls = readFileSync(join(work, 'calls.txt'), 'utf8').trim().split('\n').map((line) => JSON.parse(line));
    assert.deepEqual(calls.map((c) => c.name), ['setup', 'tesseract', 'models', 'ffmpeg', 'notices', 'tauri', 'desktop', 'tauri']);
    assert.deepEqual(calls.find((c) => c.name === 'desktop').args, ['--browser-build-info']);
    const [build, bundle] = calls.filter((c) => c.name === 'tauri');
    assert.deepEqual(build.args.slice(0, 3), ['build', '--no-bundle', '--config']);
    assert.deepEqual(build.args.slice(4, 6), ['--', '--locked']);
    assert.deepEqual(bundle.args.slice(3), ['--bundles', 'none & such']);
    const flags = build.flags.split('\x1f');
    assert.deepEqual(flags.slice(0, 2), ['--cfg', 'extra']);
    assert.match(flags[2], /^--remap-path-prefix=.* & \(test\) %PATH% .*=\/app$/);
    assert.equal(flags.length, 4);
    assert.equal(build.plain, undefined);
    for (const call of [build, bundle]) {
      const config = call.args[call.args.indexOf('--config') + 1];
      assert.ok(config.includes(' & (test) %PATH% '), config);
      assert.ok(JSON.parse(readFileSync(config, 'utf8')).bundle.resources);
      assert.equal(JSON.parse(readFileSync(config, 'utf8')).bundle.windows, undefined);
      assert.ok(existsSync(join(call.cwd, 'src-tauri/tauri.conf.json')), call.cwd);
      const { identifier, productName } = JSON.parse(readFileSync(config, 'utf8'));
      assert.deepEqual([identifier, productName, call.target, call.lto], [undefined, undefined, undefined, undefined]);
    }

    // A trial shares neither its folder nor its name, data and updates with a real installer, and CI makes none.
    assert.throws(() => pack(['--trial'], { CI: 'true' }), /only for the computer that built it/);
    writeFileSync(join(work, 'calls.txt'), '');
    pack(['--trial', 'none'], { CI: undefined });
    const trial = readFileSync(join(work, 'calls.txt'), 'utf8').trim().split('\n').map((line) => JSON.parse(line)).filter((c) => c.name === 'tauri');
    assert.equal(trial.length, 2);
    for (const call of trial) {
      const config = JSON.parse(readFileSync(call.args[call.args.indexOf('--config') + 1], 'utf8'));
      assert.deepEqual([config.productName, config.identifier], ['QuireHut Trial', 'studio.foliofern.desktop.trial']);
      assert.deepEqual([config.plugins.updater.endpoints, config.bundle.fileAssociations], [[], null]);
      assert.equal(config.bundle.windows.nsis.installerHooks, null);
      assert.ok(call.target.endsWith(join('target', 'trial')) && call.lto === 'off', call.target);
    }
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
});

test('no script hands its arguments to a shell', () => {
  for (const dir of ['scripts', '.github', 'tests/fixtures', 'tests/ui'])
    for (const file of readdirSync(join(root, dir)).filter((f) => f.endsWith('.mjs') && !f.endsWith('.test.mjs')))
      assert.doesNotMatch(readFileSync(join(root, dir, file), 'utf8'), /\bshell:(?!\s*false)/, join(dir, file));
});

test('the Windows installers and the Linux setup offer QuireHut for every file type of the app', () => {
  const read = (path) => readFileSync(join(root, path), 'utf8');
  const associations = JSON.parse(read('apps/desktop/src-tauri/tauri.conf.json')).bundle.fileAssociations;
  const registered = [...read('apps/desktop/src-tauri/installer-common.nsh').matchAll(/SupportedTypes" "\.([^"]+)"/g)].map((m) => m[1]);
  assert.deepEqual(registered.sort(), associations.flatMap((t) => t.ext).sort());
  const types = associations.map((t) => t.mimeType);
  const list = read('packaging/install.py').match(/"MimeType": \(([^)]+)\)/)[1];
  const offered = [...list.matchAll(/"([^"]*)"/g)].flatMap((m) => m[1].split(';')).filter(Boolean);
  assert.deepEqual(offered.sort(), types.sort());
});

test('the Linux setup draws only layers that are packed with it', () => {
  const art = join(root, 'apps/desktop/src-tauri/artwork/setup');
  const layers = readFileSync(join(root, 'packaging/install.py'), 'utf8').match(/LAYERS = \(([^)]+)\)/)[1];
  const named = [...layers.matchAll(/"([^"]+)"/g)].map((m) => `setup-${m[1]}.png`);
  const styled = [...readFileSync(join(art, 'setup.css'), 'utf8').matchAll(/url\("([^"]+)"\)/g)].map((m) => m[1]);
  assert.deepEqual(readdirSync(art).sort(), [...named, 'setup.css'].sort());
  assert.deepEqual(styled.sort(), named.sort());
});
