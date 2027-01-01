#!/usr/bin/env node
// Checks QuireHut for the other systems on this computer, before CI does.
//
//   node scripts/platforms.mjs                            says what this computer can check, and what it cannot
//   node scripts/platforms.mjs lint [system…]             Clippy for the whole workspace, warnings are errors
//   node scripts/platforms.mjs test [system…]             builds the tests, and runs them where that is possible
//   node scripts/platforms.mjs installer [system…]        a trial installer, never for other people. It is tried too
//   node scripts/platforms.mjs run linux[-amd64] <command…>   anything else in the Linux machine
//
// scripts/caches.mjs shows what these builds take on the disk and deletes them.
//
// Systems: windows, linux, linux-amd64, mac-intel, mac. Without one, all that are quick here: linux-amd64 is left out,
// because another processor is imitated for it. --again repeats what already passed on exactly these files.
// --changed takes only the systems whose own code this branch changed, which is often none.
//
// Windows code is compiled with cargo-xwin and LLVM. Nothing here runs it. The code for Macs with Intel runs through
// Rosetta. Linux runs in Docker, with the packages and versions of ci.yml. None of them replaces the ci and release
// workflows, which belong to a version.
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
  copyFileSync,
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  readlinkSync,
  realpathSync,
  rmSync,
  statfsSync,
  writeFileSync,
} from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { delimiter, dirname, join, posix, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { changedFiles } from './affected.mjs';
import { detach } from './package.mjs';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const windows = 'x86_64-pc-windows-msvc';
const crossed = join(root, 'target/platform-clippy');
// As in CI. These builds are read and run once, so what only helps a debugger or the next small edit would fill the disk.
const lean = { CARGO_PROFILE_DEV_DEBUG: '0', CARGO_PROFILE_TEST_DEBUG: '0', CARGO_INCREMENTAL: '0' };
const intel = 'x86_64-apple-darwin';
const read = (command, args, options = {}) => {
  const { status, stdout } = spawnSync(command, args, { cwd: root, encoding: 'utf8', ...options });
  return status === 0 ? stdout : '';
};
const targets = () => read('rustup', ['target', 'list', '--installed']).split(/\s+/);

/** What cargo-xwin sets for Cargo and the C compiler, or why Windows code cannot be compiled here. */
export function windowsTools() {
  if (process.platform === 'win32') return { missing: 'this is Windows, so the ordinary commands check it' };
  if (!targets().includes(windows)) return { missing: `run: rustup target add ${windows}` };
  const llvm = ['/opt/homebrew/opt/llvm/bin', '/usr/local/opt/llvm/bin'].filter((dir) => existsSync(join(dir, 'clang-cl')));
  const env = { ...process.env, PATH: [...llvm, process.env.PATH].join(delimiter) };
  for (const [tool, from] of [
    ['clang-cl', 'llvm'],
    ['lld-link', 'lld'],
    ['llvm-rc', 'llvm'],
    ['nasm', 'nasm'],
  ])
    if (!read('sh', ['-c', `command -v ${tool}`], { env })) return { missing: `${tool} is not installed (${from})` };
  if (!read('cargo', ['xwin', '--version'], { env })) return { missing: 'run: cargo install cargo-xwin --locked' };
  // The headers and libraries of Microsoft have a licence of their own. A person accepts it, not this script.
  const caches = [process.env.XWIN_CACHE_DIR, join(homedir(), 'Library/Caches/cargo-xwin'), join(homedir(), '.cache/cargo-xwin')];
  if (!caches.some((dir) => dir && existsSync(join(dir, 'xwin/DONE'))))
    return {
      missing: `the Windows SDK is not here. Read https://go.microsoft.com/fwlink/?LinkId=2086102, then run: cargo xwin cache xwin`,
    };
  const settings = read('cargo', ['xwin', 'env', '--target', windows], { env });
  for (const [, name, value] of settings.matchAll(/^export (\w+)=(.*);$/gm))
    if (name !== 'PATH') env[name] = value.replace(/^'([^]*)'$/, '$1');
  // This check only links. Even with debug info off, MSVC targets ask the
  // linker to write a separate symbol database for every test executable.
  const flags = 'CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS';
  env[flags] = `${env[flags] ?? ''} -Clink-arg=/DEBUG:NONE`.trim();
  // Microsoft's compiler offers every SSE instruction and knows its own functions without a header. Clang wants both said.
  for (const name of ['CFLAGS', 'CXXFLAGS'])
    env[`${name}_${windows.replaceAll('-', '_')}`] += ' -msse4.1 -Wno-error=implicit-function-declaration';
  return { env };
}

/** The versions and packages of the Linux jobs, so that they are written down once. */
export function linuxRecipe(workflow = readFileSync(join(root, '.github/workflows/ci.yml'), 'utf8'), dir = root) {
  const one = (pattern) => {
    const found = pattern.exec(workflow)?.[1];
    if (!found) throw new Error(`ci.yml no longer has ${pattern}. Correct scripts/platforms.mjs.`);
    return found;
  };
  const lists = [...workflow.matchAll(/ci-linux\.sh prepare ((?:[^\n]*\\\n)*[^\n]*)/g)].map(([, list]) =>
    list.replaceAll('\\\n', ' ').trim().split(/\s+/),
  );
  // What a package needs besides. The machines of GitHub already have CMake.
  const release = readFileSync(join(dir, '.github/workflows/release.yml'), 'utf8');
  const build = /install -y (libwebkit2gtk-4\.1-dev [^\n]*)/.exec(release)?.[1];
  if (!build) throw new Error('release.yml no longer lists the packages for Linux. Correct scripts/platforms.mjs.');
  lists.push(build.trim().split(/\s+/), ['cmake']);
  return {
    RUST: one(/rustup toolchain install (\d+\.\d+\.\d+)/),
    NODE: one(/node-version: (\d+)/),
    PNPM: one(/pnpm\/action-setup@[^\n]*\n\s+with: \{ version: (\d+) \}/),
    NEXTEST: one(/NEXTEST_VERSION: "([\d.]+)"/),
    NEXTEST_AMD64: one(/target=x86_64-unknown-linux-gnu sum=([0-9a-f]{64})/),
    // CI has no Linux machine with this processor. The publisher lists this digest beside the file.
    NEXTEST_ARM64: '991bd6d0abb41769429936b95e3ae3f925e61a6098cc205d73aca3b1bffabe80',
    PACKAGES: [...new Set(lists.flat())].sort().join(' '),
  };
}

const gib = 1024 ** 3;
// Read the machine once. The result and the container must name the same processor.
let machine;
const dockerTools = () => (machine ??= dockerInfo());
function dockerInfo() {
  const info = read('docker', ['info', '--format', '{{.NCPU}} {{.MemTotal}} {{.OSType}} {{.Architecture}}']).trim();
  if (!info) return { missing: 'start Docker, or install it' };
  const [cpus, memory, os, cpu] = info.split(' ');
  if (os !== 'linux') return { missing: 'Docker runs Windows containers here' };
  // One compiler takes over a gigabyte, and the machine of Docker often has less memory than the computer.
  return { jobs: Math.max(1, Math.min(Number(cpus), Math.floor(Number(memory) / (1.3 * gib)))), arm: /aarch64|arm64/.test(cpu) };
}

const docker = (args, options = {}) => spawnSync('docker', args, { cwd: root, stdio: 'inherit', ...options });
const stop = (message) => {
  console.error(message);
  process.exit(1);
};

const machineFile = 'scripts/linux.Dockerfile';
/** A name for the versions and packages that the Linux machine of a checkout has now. */
export function imageMark(dir = root) {
  const recipe = linuxRecipe(readFileSync(join(dir, '.github/workflows/ci.yml'), 'utf8'), dir);
  const hash = createHash('sha256').update(readFileSync(join(dir, machineFile)));
  return hash.update(JSON.stringify(recipe)).digest('hex').slice(0, 12);
}

/** Makes the image once for each set of versions and packages. */
function linuxImage(arch) {
  const recipe = linuxRecipe();
  const name = `quirehut-linux:${arch}-${imageMark()}`;
  if (read('docker', ['image', 'inspect', name])) return name;
  console.log(`Making the Linux machine (${arch}). This downloads about 1 GB, once.`);
  const empty = mkdtempSync(join(tmpdir(), 'quirehut-image-'));
  const values = Object.entries(recipe).flatMap(([key, value]) => ['--build-arg', `${key}=${value}`]);
  const { status } = docker([
    'build',
    '--quiet',
    '--platform',
    `linux/${arch}`,
    '-t',
    name,
    '--label',
    label,
    '-f',
    join(root, machineFile),
    ...values,
    empty,
  ]);
  rmSync(empty, { recursive: true });
  if (status !== 0) stop('The Linux machine could not be made.');
  return name;
}

// Cargo would take the results of another checkout for its own, because all are /work in there.
const own = createHash('sha256').update(realpathSync.native(root)).digest('hex').slice(0, 10);
export const ownVolumes = new RegExp(`^quirehut-(build|packages)-(arm64|amd64)-${own}$`);
/** Says later whose they are, so that scripts/caches.mjs never has to guess. */
export const label = `quirehut.checkout=${realpathSync.native(root)}`;
const packages = join(root, 'target/packages-linux');

/** Runs a shell command in the Linux machine. Whatever took time to fetch or compile stays in volumes. */
function linux(arch, script, args = [], extra = {}) {
  const { jobs, missing } = dockerTools();
  if (missing) stop(`Linux: ${missing}.`);
  const image = linuxImage(arch);
  const vendor = join(root, 'vendor');
  const linked = lstatSync(vendor, { throwIfNoEntry: false })?.isSymbolicLink();
  const volumes = {
    '/cache/cargo': 'quirehut-cargo',
    '/cache/pnpm': `quirehut-pnpm-${arch}`,
    // A folder of the checkout, so that a package made in there does not mix with one of this computer.
    '/work/target': `quirehut-build-${arch}-${own}`,
    '/work/apps/desktop/node_modules': `quirehut-packages-${arch}-${own}`,
    // The engines here are those of this computer. A link in the checkout leads to the same place in there.
    [linked ? readlinkSync(vendor) : '/work/vendor']: `quirehut-vendor-${arch}`,
  };
  // Docker takes a comma for the next setting, so such a volume stays without the label and is only named later.
  const mine = (source) => source.endsWith(own) && !/[,"]/.test(label);
  const volume = (source, target) =>
    `type=volume,source=${source},target=${target}${mine(source) ? `,volume-label=${label}` : ''}`;
  mkdirSync(join(root, 'apps/desktop/node_modules'), { recursive: true });
  mkdirSync(join(root, 'apps/desktop/dist'), { recursive: true });
  mkdirSync(packages, { recursive: true });
  if (!linked) mkdirSync(vendor, { recursive: true });
  const mounts = [`type=bind,source=${root},target=/work`, `type=bind,source=${packages},target=/packages`];
  for (const [target, source] of Object.entries(volumes)) mounts.push(volume(source, target));
  if (existsSync(vendor)) mounts.push(`type=bind,source=${realpathSync(vendor)},target=/engines,readonly`);
  // Crates that were fetched here need no second download.
  const cache = join(process.env.CARGO_HOME ?? join(homedir(), '.cargo'), 'registry/cache');
  if (existsSync(cache)) mounts.push(`type=bind,source=${cache},target=/crates,readonly`);
  const known = execFileSync('docker', ['volume', 'ls', '--quiet', '--filter', 'name=quirehut-'], { cwd: root, encoding: 'utf8' });
  const existing = new Set(known.split(/\s+/));
  const fresh = Object.values(volumes).filter((name) => !existing.has(name));
  if (fresh.length) {
    // A new volume belongs to the administrator.
    const at = Object.entries(volumes).filter(([, name]) => fresh.includes(name));
    const made = at.flatMap(([target, source]) => ['--mount', volume(source, target)]);
    docker([
      'run',
      '--rm',
      '--user',
      'root',
      '--platform',
      `linux/${arch}`,
      ...made,
      image,
      'chown',
      'builder',
      ...at.map(([to]) => to),
    ]);
  }
  const triple = arch === 'arm64' ? 'aarch64-unknown-linux-gnu' : 'x86_64-unknown-linux-gnu';
  const env = {
    CARGO_BUILD_JOBS: jobs,
    NEXTEST_TEST_THREADS: jobs,
    VITEST_MAX_WORKERS: Math.min(4, jobs),
    QHEAVY_HELD: 1,
    CARGO_TARGET_DIR: '/work/target',
    ...lean,
    [`CARGO_TARGET_${triple.toUpperCase().replaceAll('-', '_')}_RUSTFLAGS`]: '-Clink-arg=-fuse-ld=mold',
    ...extra,
  };
  const { status } = docker([
    'run',
    '--rm',
    '--init',
    ...(process.stdout.isTTY ? ['--tty'] : []),
    '--platform',
    `linux/${arch}`,
    ...mounts.flatMap((mount) => ['--mount', mount]),
    ...Object.entries(env).flatMap(([key, value]) => ['--env', `${key}=${value}`]),
    image,
    'bash',
    '-euo',
    'pipefail',
    '-c',
    `${prepare}\n${script}`,
    'quirehut',
    ...args,
  ]);
  return status ?? 1;
}
// Crates and models of this computer are used as they are. The engines of Linux are fetched by setup.mjs, once.
const prepare = `
for from in /crates/*/; do
  [ -d "$from" ] || continue
  to=$CARGO_HOME/registry/cache/$(basename "$from")
  mkdir -p "$to"
  cp -n "$from"*.crate "$to/" 2>/dev/null || true
done
for name in models; do
  if [ -d "/engines/$name" ] && [ ! -e "vendor/$name" ]; then cp -r "/engines/$name" "vendor/$name"; fi
done
node scripts/setup.mjs > /tmp/setup.log 2>&1 || { cat /tmp/setup.log; exit 1; }
`;
const page = 'pnpm --dir apps/desktop install --frozen-lockfile --prefer-offline --reporter=silent';
// The Linux release also compiles the live Browser. Keep both configurations, as in CI.
const preview = 'ff-worker/heif,quirehut-desktop/project-preview';
const lintLinux = ['ff-worker/heif', preview]
  .map((features) => `cargo clippy --locked --workspace --all-targets --features ${features} -- -D warnings`)
  .join('\n');

const windowsLint = ['clippy', '--locked', '--workspace', '--all-targets', '--target', windows, '--', '-D', 'warnings'];
/** Cargo for another target. Its results have a folder of their own, so that nothing here waits for it or changes with it. */
function cross(args, env = process.env) {
  return (
    spawnSync('cargo', args, {
      cwd: root,
      stdio: 'inherit',
      env: { ...env, ...lean, CARGO_TARGET_DIR: crossed },
    }).status ?? 1
  );
}

/** The oldest macOS that the application supports, as in CI. Without it Rust takes one that lacks libraries we use. */
const intelEnv = () => {
  const { bundle } = JSON.parse(readFileSync(join(root, 'apps/desktop/src-tauri/tauri.conf.json'), 'utf8'));
  return { ...process.env, MACOSX_DEPLOYMENT_TARGET: bundle.macOS.minimumSystemVersion };
};
/** Runs the Intel tests on this Mac. The other programs that they start may be those of the Mac itself. */
function testIntel() {
  const engine = join(crossed, 'pdfium-mac-x64');
  mkdirSync(dirname(engine), { recursive: true });
  const { status } = spawnSync(process.execPath, ['scripts/setup.mjs', '--pdfium', 'mac-x64', engine], {
    cwd: root,
    stdio: 'inherit',
  });
  if (status !== 0) return 1;
  // The same choice of Python as in scripts/test.sh, which also says how to install the packages.
  const paths = [[join(root, 'vendor/test-python/bin'), process.env.PATH].join(delimiter), process.env.PATH];
  const packages = ['-I', '-c', 'import docx, pptx, openpyxl, PIL, numpy'];
  const PATH = paths.find((path) => spawnSync('python3', packages, { env: { ...process.env, PATH: path } }).status === 0);
  if (!PATH) stop('The tests need a Python with python-docx, python-pptx, openpyxl, pillow and numpy.');
  const env = { ...intelEnv(), PATH, FF_PDFIUM_FOR_TESTS: engine };
  const which = ['--locked', '--workspace', '--target', intel];
  return cross(['build', ...which], env) || cross(['nextest', 'run', '--config-file', '.github/nextest.toml', ...which], env);
}
const later = (ms) => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
/** Makes a trial disk image and uses the application inside it. It has a name and a place for its data of its own. */
function macInstaller() {
  const made = join(root, 'target/trial/release/bundle/dmg');
  const { status } = spawnSync(process.execPath, ['scripts/package.mjs', '--trial', 'app,dmg'], { cwd: root, stdio: 'inherit' });
  if (status !== 0) return 1;
  const images = readdirSync(made).filter((name) => name.endsWith('.dmg'));
  if (images.length !== 1) stop(`Expected one disk image, found ${images.length}.`);
  const work = mkdtempSync(join(tmpdir(), 'quirehut-try-'));
  const volume = join(work, 'volume');
  mkdirSync(volume);
  execFileSync('hdiutil', ['attach', '-quiet', join(made, images[0]), '-nobrowse', '-readonly', '-mountpoint', volume]);
  let window;
  try {
    const bundle = join(volume, 'QuireHut Trial.app');
    execFileSync('codesign', ['--verify', '--deep', '--strict', bundle], { stdio: 'inherit' });
    const cli = (...args) => execFileSync(join(bundle, 'Contents/MacOS/quirehut-cli'), args, { encoding: 'utf8' });
    const { version } = JSON.parse(readFileSync(join(root, 'apps/desktop/package.json'), 'utf8'));
    if (cli('--version').trim() !== `quirehut-cli ${version}`) throw new Error('The image has another version.');
    const page = join(root, 'crates/pdf/tests/made/writer.pdf');
    // The worker and the PDF engine have to be found inside the application.
    if (!cli('inspect', page).includes('writer.pdf')) throw new Error('The packaged command could not read a PDF.');
    const history = join(homedir(), 'Library/Application Support/studio.foliofern.desktop.trial/history.json');
    const began = Math.floor(Date.now() / 1000);
    const opened = () =>
      existsSync(history) && JSON.parse(readFileSync(history, 'utf8')).some(({ path, at }) => path === page && at >= began);
    window = spawn(join(bundle, 'Contents/MacOS/QuireHut'), [page], { stdio: 'ignore' });
    for (let left = 60; !opened(); left--) {
      if (!left) throw new Error('The application did not open a PDF within 30 seconds.');
      later(500);
    }
    console.log('The application started from the disk image and opened a PDF.');
    return 0;
  } catch (error) {
    console.error(error.message);
    return 1;
  } finally {
    window?.kill();
    later(1500);
    detach(volume);
    rmSync(work, { recursive: true });
  }
}
const rosetta = () => spawnSync('arch', ['-x86_64', '/usr/bin/true']).status === 0;

// A package whose programs do not find their engines still installs and starts, so it has to draw a page.
const tryLinux = `tried=$(mktemp -d)
dpkg-deb -x target/trial/release/bundle/deb/*.deb "$tried"
"$tried/usr/bin/quirehut-cli" convert crates/pdf/tests/made/writer.pdf --to png --out "$tried/pages"
find "$tried/pages" -name '*.png' -size +1k | grep -q . || { echo 'The package could not draw a PDF.' >&2; exit 1; }
rm -r "$tried"`;

const linuxReady = () =>
  process.platform === 'linux' ? 'this is Linux, so the ordinary commands check it' : dockerTools().missing;

export const systems = {
  windows: {
    name: 'Windows',
    ready: () => windowsTools().missing,
    lint: () => cross(windowsLint, windowsTools().env),
    test: () => cross(['test', '--locked', '--workspace', '--no-run', '--target', windows], windowsTools().env),
    note: 'The tests were compiled and linked, not run.',
  },
  'mac-intel': {
    name: 'macOS on Intel',
    ready: () =>
      process.platform !== 'darwin'
        ? 'only a Mac has the libraries of macOS'
        : targets().includes(intel)
          ? rosetta()
            ? undefined
            : 'Rosetta is not installed'
          : `run: rustup target add ${intel}`,
    lint: () =>
      cross(['clippy', '--locked', '--workspace', '--all-targets', '--target', intel, '--', '-D', 'warnings'], intelEnv()),
    test: testIntel,
    note: 'The tests ran through Rosetta, not on an Intel processor.',
  },
  mac: {
    name: 'macOS',
    ready: () => (process.platform === 'darwin' ? undefined : 'only a Mac makes disk images'),
    installer: macInstaller,
  },
  linux: {
    name: 'Linux',
    ready: linuxReady,
    arch: () => (dockerTools().arm ? 'arm64' : 'amd64'),
  },
  'linux-amd64': { name: 'Linux on x64', ready: linuxReady, arch: () => 'amd64', slow: true },
};
for (const system of [systems.linux, systems['linux-amd64']]) {
  system.lint = () => linux(system.arch(), lintLinux);
  system.test = () =>
    linux(system.arch(), `${page}\nsh scripts/test.sh\ncargo test --locked --workspace --bin QuireHut --features ${preview} browser::`);
  system.installer = () =>
    linux(
      system.arch(),
      `${page}\nrm -f target/trial/release/bundle/deb/*.deb\nnode scripts/package.mjs --trial\n${tryLinux}\ncp target/trial/release/bundle/deb/*.deb /packages/`,
    );
}

const source = (file) => (existsSync(join(root, file)) ? readFileSync(join(root, file), 'utf8') : '');
/** The conditions of a Rust file: those inside it, and those where it and the modules around it are declared. */
function conditions(file, text) {
  // A file that `path` chooses for one system is at least named after it.
  const named = /(^|[/_])(windows|linux|mac|macos|unix)(?=_|\/|\.rs$)/.exec(file) ? ['unix'] : [];
  const inside = [...named, ...text(file).matchAll(/\bcfg(?:_attr)?!?\s*\(([^\];{}]*)/g)].map((found) =>
    typeof found === 'string' ? found : found[1],
  );
  for (let at = file; /\/src\/./.test(at);) {
    const name = posix.basename(at, '.rs');
    const dir = posix.dirname(at);
    const module = name === 'mod' ? posix.basename(dir) : name;
    const outer = name === 'mod' ? posix.dirname(dir) : dir;
    const declared = new RegExp(`((?:#\\[[^\\]]*\\]\\s*)+)(?:pub(?:\\([^)]*\\))?\\s+)?mod\\s+${module}\\s*[;{]`, 'g');
    const parents = [`${outer}.rs`, ...['mod', 'lib', 'main'].map((n) => `${outer}/${n}.rs`)].filter((p) => p !== at && text(p));
    for (const parent of parents) for (const [, marks] of text(parent).matchAll(declared)) inside.push(marks);
    // Go on with the module around this one, until the crate itself.
    const next = parents.find((p) => !/\/(lib|main)\.rs$/.test(p));
    if (!next) break;
    at = next;
  }
  return inside.join('\n');
}

/**
 * The systems whose own code is in these files. The ordinary checks read everything else, and code for other systems
 * only differs where the source names one, or where a library or a setting of the build changes.
 */
export function systemsOf(files, text = source) {
  const found = new Set();
  for (const file of files) {
    if (/(^|\/)Cargo\.(toml|lock)$|(^|\/)build\.rs$|^\.cargo\/|^packaging\/engines\.json$/.test(file))
      return Object.keys(systems);
    if (/tauri\.windows\.conf\.json$|\.nsh$/.test(file)) found.add('windows');
    if (/^\.github\/ci-linux\.sh$|^scripts\/(linux\.Dockerfile|platforms\.mjs)$/.test(file)) found.add('linux');
    if (!file.endsWith('.rs')) continue;
    const said = conditions(file, text);
    if (/\bwindows\b|\bunix\b|target_(os|family|env)/.test(said)) found.add('windows').add('linux');
    if (/feature\s*=\s*"project-preview"/.test(said)) found.add('linux');
    if (/target_(arch|pointer_width|feature)/.test(said)) for (const id of Object.keys(systems)) found.add(id);
  }
  return Object.keys(systems).filter((id) => found.has(id));
}

/** A name for exactly the files as they are now, also those that are not committed. Nothing is written to the repository. */
export function filesNow(at = root) {
  const git = (args, env) =>
    execFileSync('git', args, {
      cwd: at,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'pipe'],
      env: { ...process.env, ...env },
    }).trim();
  const work = mkdtempSync(join(tmpdir(), 'quirehut-files-'));
  try {
    const index = resolve(at, git(['rev-parse', '--git-path', 'index']));
    const objects = resolve(at, git(['rev-parse', '--git-path', 'objects']));
    copyFileSync(index, join(work, 'index'));
    const env = { GIT_INDEX_FILE: join(work, 'index'), GIT_OBJECT_DIRECTORY: work, GIT_ALTERNATE_OBJECT_DIRECTORIES: objects };
    git(['add', '--all'], env);
    return git(['write-tree'], env);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}
const passed = join(root, 'target/platforms.json');
const results = () => (existsSync(passed) ? JSON.parse(readFileSync(passed, 'utf8')) : {});

/** Does one task for several systems, one after the other. Returns the systems that failed. */
export function runTask(task, names, again = false) {
  const failed = [];
  for (const id of names) {
    const system = systems[id];
    const missing = system.ready();
    if (missing) {
      failed.push(`${system.name} was not checked: ${missing}`);
      continue;
    }
    if (!system[task]) {
      failed.push(`${system.name} has no ${task} here`);
      continue;
    }
    const compiler = read('rustc', ['-vV']);
    const state = () => createHash('sha256').update(`${filesNow()} ${compiler} ${system.arch?.() ?? id}`).digest('hex');
    const now = state();
    if (!again && task !== 'installer' && results()[`${task} ${id}`] === now) {
      console.log(`${system.name}: passed before on exactly these files.`);
      continue;
    }
    const free = statfsSync(root);
    if ((free.bavail * free.bsize) / gib < 15) stop('Less than 15 GB of disk is free. That is too little for another system.');
    console.log(`\n${system.name}: ${task}`);
    const began = Date.now();
    const status = system[task]();
    console.log(`${system.name}: ${task} ${status === 0 ? 'passed' : 'FAILED'} in ${Math.round((Date.now() - began) / 1000)} s`);
    if (status !== 0) failed.push(`${system.name} failed`);
    else {
      if (task === 'test' && system.note) console.log(system.note);
      // Files that changed meanwhile were not what was checked.
      if (state() !== now) continue;
      mkdirSync(dirname(passed), { recursive: true });
      writeFileSync(passed, JSON.stringify({ ...results(), [`${task} ${id}`]: now }, null, 1));
    }
  }
  return failed;
}

function main(given) {
  const own = given[0] === 'run' ? [] : ['--again', '--changed'];
  const again = own.length > 0 && given.includes('--again');
  const [task, ...rest] = given.filter((word) => !own.includes(word));
  if (!task) {
    for (const [id, system] of Object.entries(systems)) {
      const missing = system.ready();
      const can = ['lint', 'test', 'installer'].filter((name) => system[name]);
      console.log(`${id.padEnd(12)} ${missing ? `no: ${missing}` : `${can.join(', ')}${system.slow ? ' (slow)' : ''}`}`);
    }
    return 0;
  }
  const names = task === 'run' ? rest.splice(0, 1) : rest;
  const unknown = names.filter((name) => !systems[name]);
  if (
    !['lint', 'test', 'installer', 'run'].includes(task) ||
    unknown.length ||
    (task === 'run' && (!names.length || !rest.length))
  )
    stop(
      'Usage: node scripts/platforms.mjs [lint | test | installer] [windows | linux | linux-amd64 | mac-intel | mac]… [--changed] [--again]',
    );
  // One queue for all agents and checkouts, as for every other heavy command.
  if (!process.env.QHEAVY_HELD && process.platform !== 'win32') {
    const { status } = spawnSync(
      'bash',
      [join(root, 'scripts/heavy'), process.execPath, fileURLToPath(import.meta.url), ...given],
      {
        stdio: 'inherit',
      },
    );
    return status ?? 1;
  }
  if (task === 'run') {
    if (!systems[names[0]].arch) stop('Only Linux has a machine of its own here.');
    return linux(systems[names[0]].arch(), '"$@"', rest);
  }
  let wanted = names.length
    ? names
    : Object.keys(systems).filter((id) => !systems[id].slow && systems[id][task] && !systems[id].ready());
  if (own.length && given.includes('--changed')) {
    const touched = systemsOf(changedFiles(root).files);
    wanted = wanted.filter((id) => touched.includes(id));
    if (!wanted.length) console.log('Nothing that was changed differs between the systems.');
  }
  const failed = runTask(task, wanted, again);
  if (failed.length) console.error(`\n${failed.join('\n')}`);
  return failed.length ? 1 : 0;
}
if (import.meta.main) process.exitCode = main(process.argv.slice(2));
