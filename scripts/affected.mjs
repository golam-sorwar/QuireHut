#!/usr/bin/env node
// Names the narrowest local checks for the files you changed: `node scripts/affected.mjs`. With --run it also runs them.
// It is a help while you work, never evidence for a release, and it does not decide what CI runs.
// scripts/check.mjs --tests runs the same tests after it has read the code.
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { availableParallelism, totalmem } from 'node:os';
import { dirname, join, posix, relative, resolve, sep } from 'node:path';
import { pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';

const escaped = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
const page = 'apps/desktop';
export const WEBSITE = 'The website is not built here. The checks of a pull request build it, or: cd docs && pnpm build';
/** A file as another one names it. A name without an ending is also an ordinary word, so it needs its folder. */
const mention = (file) => {
  const name = posix.basename(file).includes('.') ? posix.basename(file) : file;
  return new RegExp(`(?:^|[/"'\`\\s])${escaped(name)}(?![\\w.-]*\\w)`, 'm');
};

function under(root, dir, end) {
  if (!existsSync(join(root, dir))) return [];
  return readdirSync(join(root, dir), { recursive: true, withFileTypes: true })
    .filter((e) => e.isFile() && end.test(e.name) && !/(^|[\\/])(node_modules|target|dist)([\\/]|$)/.test(e.parentPath))
    .map((e) => relative(root, join(e.parentPath, e.name)).split(sep).join('/'));
}

/** Follows `mod` lines from the first file of a program, as the compiler does. Gives each file its module. */
export function modules(first, read, known) {
  const found = new Map();
  const follow = (file, module, inFolder) => {
    if (found.has(file)) return;
    found.set(file, module);
    const dir = posix.dirname(file);
    const own = inFolder ? dir : posix.join(dir, posix.basename(file, '.rs'));
    for (const [, path, name] of read(file).matchAll(
      /^[ \t]*(?:#\[path\s*=\s*"([^"]+)"\]\s*)?(?:#\[[^\]\n]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;/gm,
    )) {
      const inside = module ? `${module}::${name}` : name;
      const places = path
        ? [[posix.join(dir, path), true]]
        : [
            [`${own}/${name}.rs`, false],
            [`${own}/${name}/mod.rs`, true],
          ];
      const place = places.find(([to]) => known(to));
      if (place) follow(place[0], inside, place[1]);
    }
  };
  follow(first, '', true);
  return found;
}

const tested = (source) => /#\[(?:\w+::)?test\b|#\[ts\(export/.test(source);

function rustPackages(root, read) {
  const members = readFileSync(join(root, 'Cargo.toml'), 'utf8').match(/^members\s*=\s*\[([^\]]*)\]/m)?.[1] ?? '';
  return [...members.matchAll(/"([^"]+)"/g)].map(([, dir]) => {
    const manifest = read(`${dir}/Cargo.toml`);
    const name = manifest.match(/^\[package\][^[]*?^name\s*=\s*"([^"]+)"/ms)[1];
    const program = manifest.match(/^\[\[bin\]\][^[]*?^name\s*=\s*"([^"]+)"/ms)?.[1] ?? name;
    const sources = under(root, dir, /\.rs$/);
    const known = (file) => sources.includes(file);
    const targets = [
      ['--lib', `${dir}/src/lib.rs`],
      [`--bin ${program}`, `${dir}/src/main.rs`],
    ].filter(([, first]) => known(first));
    const suites = sources.filter((f) => posix.dirname(f) === `${dir}/tests`);
    return {
      dir,
      name,
      sources,
      targets: targets.map(([flag, first]) => ({ flag, files: modules(first, read, known) })),
      bottom: !/^ff-\w+\s*=\s*\{\s*path/m.test(manifest),
      suites: suites.map((first) => ({ name: posix.basename(first, '.rs'), files: [...modules(first, read, known).keys()] })),
    };
  });
}

/** Tests of one package: whole targets, filters for unit tests, and suites. */
class Chosen {
  all = false;
  units = new Map();
  suites = new Set();
  unit(flag, filter) {
    if (!this.units.has(flag)) this.units.set(flag, new Set());
    this.units.get(flag).add(filter);
  }
  /** For Cargo alone: one command for each target that needs other filters. */
  commands(name, { small, heif }) {
    const threads = small ? ['--test-threads=1'] : [];
    // Only the worker has the feature that .cargo/config.toml turns on. Cargo refuses it for other packages.
    const cargo = ['cargo', 'test', '--locked', '-p', name, ...(heif && name === 'ff-worker' ? HEIF : [])];
    const command = (flags, filters = []) => {
      const words = [...filters, ...threads];
      return [...cargo, ...flags, ...(words.length ? ['--', ...words] : [])];
    };
    if (this.all) return [command([])];
    const list = [...this.units].map(([flag, filters]) => command(flag.split(' '), widest(filters)));
    if (this.suites.size) list.push(command([...this.suites].sort().flatMap((s) => ['--test', s])));
    return list;
  }
  /** For nextest: the targets to build, and which of their tests to run. */
  wanted(p) {
    const units = this.all ? new Map(p.targets.map(({ flag }) => [flag, new Set([''])])) : this.units;
    const suites = this.all ? p.suites.map((s) => s.name) : [...this.suites];
    const own = `package(=${p.name})`;
    return {
      flags: [...[...units.keys()].map((f) => f.split(' ')), ...suites.sort().map((s) => ['--test', s])],
      tests: [
        ...[...units].map(([flag, filters]) => {
          const names = widest(filters).map((f) => `test(/^${f}/)`);
          return `(${own} & kind(${flag === '--lib' ? 'lib' : 'bin'})${names.length ? ` & (${names.join(' | ')})` : ''})`;
        }),
        ...(suites.length ? [`(${own} & (${suites.map((s) => `binary(=${s})`).join(' | ')}))`] : []),
      ],
    };
  }
}
const HEIF = ['--features', 'ff-worker/heif'];
/** A filter that is part of another one adds nothing, and none at all means every test. */
const widest = (filters) =>
  filters.has('') ? [] : [...filters].filter((f) => ![...filters].some((g) => g !== f && f.startsWith(g))).sort();

/**
 * One nextest run for all chosen packages. Cargo gives a library other features when it builds one package alone, and then
 * compiles over a hundred of them again. The programs at the top use every library, so naming them too keeps what a build
 * of the whole workspace left behind. The targets decide what is built, so the programs themselves are not.
 */
function together(chosen, packages, { small, heif }) {
  const top = packages.filter((p) => p.name === 'ff-worker' || !p.targets.some((t) => t.flag === '--lib'));
  // A package with none of ours below it has few libraries. Alone it is ready before the worker would be.
  const alone = [...chosen.keys()].every((p) => p.bottom);
  const names = new Set([...chosen.keys(), ...(alone ? [] : top)].map((p) => p.name));
  const wanted = [...chosen].map(([p, c]) => c.wanted(p));
  const flags = new Map(wanted.flatMap((w) => w.flags).map((f) => [f.join(' '), f]));
  const which = [...[...names].flatMap((n) => ['-p', n]), ...(heif && names.has('ff-worker') ? HEIF : [])];
  const run = [
    'cargo',
    'nextest',
    'run',
    '--config-file',
    '.github/nextest.toml',
    '--locked',
    ...which,
    ...[...flags.values()].flat(),
  ];
  return [...run, '--no-tests=pass', ...(small ? ['--test-threads=1'] : []), '-E', wanted.flatMap((w) => w.tests).join(' | ')];
}

function chooseRust(file, p, read, chosen) {
  const inner = file.slice(p.dir.length + 1);
  if (!existsSync(join(read.root, file)) || /^(Cargo\.toml|build\.rs)$/.test(inner)) return void (chosen.all = true);
  if (!file.endsWith('.rs')) {
    // A file that a test reads, for example a made-up document. The tests that name it, or its folder, are enough.
    const readers = p.suites.filter((s) => s.files.some((f) => read(f).includes(posix.basename(file))));
    const folder = posix.basename(posix.dirname(file));
    const wider = readers.length ? readers : p.suites.filter((s) => s.files.some((f) => read(f).includes(`${folder}/`)));
    if (!wider.length) return void (chosen.all = true);
    return wider.forEach((s) => chosen.suites.add(s.name));
  }
  const suites = p.suites.filter((s) => s.files.includes(file));
  if (suites.length) return suites.forEach((s) => chosen.suites.add(s.name));
  let any = false;
  for (const { flag, files } of p.targets) {
    let module = files.get(file);
    if (module === undefined) continue;
    const has = (m) => [...files].some(([f, at]) => (!m || at === m || at.startsWith(`${m}::`)) && tested(read(f)));
    // Without tests of its own, the nearest module around it speaks for the file.
    while (module && !has(module)) module = module.split('::').slice(0, -1).join('::');
    if (!has(module)) continue;
    any = true;
    chosen.unit(flag, module && `${module}::`);
  }
  // Suites that use something this file makes public, or that carry its name.
  const parts = inner
    .replace(/^src\//, '')
    .replace(/\.rs$/, '')
    .split('/');
  const items = [...read(file).matchAll(/\bpub\s+(?:async\s+)?(?:fn|struct|enum|const|static|trait)\s+(\w{6,})/g)].map(
    (m) => m[1],
  );
  const uses = items.length ? new RegExp(`\\b(?:${items.map(escaped).join('|')})\\b`) : null;
  for (const s of p.suites)
    if (parts.includes(s.name) || (uses && s.files.some((f) => uses.test(read(f))))) {
      any = true;
      chosen.suites.add(s.name);
    }
  if (!any) chosen.all = true;
}

/** Which files of the page a file names: imports, workers and files that a test reads as text. */
function pageLinks(root, read) {
  const files = under(root, `${page}/src`, /\.(ts|vue|css|json)$/).concat(under(root, `${page}/tests`, /\.(ts|json)$/));
  const all = new Set(files);
  const links = new Map();
  for (const file of files) {
    const to = new Set();
    if (/\.(ts|vue)$/.test(file))
      for (const [, named] of read(file).matchAll(/['"`]((?:@\/|\.{1,2}\/|src\/)[^'"`\n?]+)/g)) {
        const base = named.startsWith('@/')
          ? `${page}/src/${named.slice(2)}`
          : named.startsWith('src/')
            ? `${page}/${named}`
            : posix.join(posix.dirname(file), named);
        for (const end of ['', '.ts', '.vue', '/index.ts']) if (all.has(base + end)) to.add(base + end);
      }
    links.set(file, to);
  }
  return links;
}

/** The tests that are nearest to a file. Those further away, which reach it through other screens, are only counted. */
export function nearestTests(file, links) {
  const isTest = (f) => f.startsWith(`${page}/tests/`) && f.endsWith('.test.ts');
  if (isTest(file)) return { tests: [file], further: 0 };
  const users = new Map();
  for (const [from, to] of links) for (const f of to) users.set(f, [...(users.get(f) ?? []), from]);
  const seen = new Set([file]);
  let edge = [file];
  let tests = [];
  let further = 0;
  while (edge.length) {
    edge = [...new Set(edge.flatMap((f) => users.get(f) ?? []))].filter((f) => !seen.has(f));
    for (const f of edge) seen.add(f);
    const here = edge.filter(isTest);
    if (tests.length) further += here.length;
    else tests = here.sort();
  }
  return { tests, further };
}

/** Below 16 GB, one test and one compiler at a time. Below 32 GB, one heavy job at a time for all checkouts. */
const SMALL = 15 * 2 ** 30;
export const machine = {
  small: totalmem() < SMALL,
  shared: totalmem() < 2 * SMALL && process.platform !== 'win32' && !process.env.CI,
  workers: totalmem() < SMALL ? 1 : Math.max(1, Math.min(4, Math.floor(availableParallelism() / 3))),
};
/** HEIC pictures need libheif here. A computer without it, such as one in the cloud, leaves them out as the Mac in CI does. */
export const hasHeif = () => spawnSync('pkg-config', ['--exists', 'libheif']).status === 0;
export const hasNextest = () => spawnSync('cargo', ['nextest', '--version'], { stdio: 'ignore' }).status === 0;

export function affected(root, files, { small = machine.small, nextest = false, heif = true } = {}) {
  const cache = new Map();
  const read = (file) => {
    if (!cache.has(file)) cache.set(file, existsSync(join(root, file)) ? readFileSync(join(root, file), 'utf8') : '');
    return cache.get(file);
  };
  read.root = root;
  const packages = rustPackages(root, read);
  const rust = new Map();
  const forPackage = (p) => rust.get(p) ?? rust.set(p, new Chosen()).get(p);
  const notes = [];
  const pageFiles = [];
  const node = new Set();
  const flows = new Set();
  const nodeTests = ['.github', 'tests/fixtures'].flatMap((dir) => under(root, dir, /\.test\.mjs$/));
  const written = new Set();
  let bindings = false;
  const alone = [];
  for (const file of files) {
    const p = packages.find((q) => file.startsWith(`${q.dir}/`));
    if (p) {
      if (file.endsWith('.rs')) written.add(p.name);
      const system = file.match(/\/(mac|macos|windows|linux)(?:\/|\.rs$)/)?.[1].slice(0, 3);
      if (system && !{ darwin: 'mac', win32: 'win', linux: 'lin' }[process.platform]?.startsWith(system))
        notes.push(`${file} is compiled on another system only. Nothing here tests it.`);
      if (file.startsWith('crates/pdf/src/')) notes.push('PDF editing also needs the random edits that AGENTS.md names.');
      chooseRust(file, p, read, forPackage(p));
      continue;
    }
    if (/^(Cargo\.(toml|lock)|\.cargo\/|rust-toolchain)/.test(file)) {
      notes.push(`${file} reaches every package. Run scripts/test.sh once, at the end of the job.`);
      continue;
    }
    const named = mention(file);
    let known = false;
    // Some Rust tests read documents, fixtures and files of the page.
    for (const q of packages)
      for (const s of q.sources.filter((f) => /\.\.\//.test(read(f)) && named.test(read(f)))) {
        chooseRust(s, q, read, forPackage(q));
        known = true;
      }
    const before = notes.length + pageFiles.length + flows.size + bindings;
    if (file.startsWith(`${page}/src/bindings/`)) bindings = true;
    else if (file.startsWith(`${page}/src/`) || (file.startsWith(`${page}/tests/`) && /\.(ts|json)$/.test(file)))
      pageFiles.push(file);
    else if (/^apps\/desktop\/(package\.json|pnpm-lock\.yaml|vite\.config\.ts|tsconfig\.json|index\.html)$/.test(file))
      notes.push(`${file} reaches the whole page. Run pnpm build and pnpm test once, at the end of the job.`);
    else if (/^tests\/ui\//.test(file)) {
      const flow = file.match(/^tests\/ui\/flows\/([\w-]+)\.mjs$/)?.[1];
      if (flow) flows.add(flow);
    }
    if (/^(scripts|\.github|tests|packaging)\//.test(file)) {
      const near = nodeTests.filter((t) => t === file || named.test(read(t)));
      near.forEach((t) => node.add(t));
      known ||= near.length > 0;
    }
    if (file.startsWith('docs/')) notes.push(WEBSITE);
    else if (!known && !file.endsWith('.md') && before === notes.length + pageFiles.length + flows.size + bindings)
      alone.push(file);
  }
  // A change that nothing looks at must not seem checked.
  if (alone.length) notes.push(`No check here uses ${alone.join(', ')}. Try what it does.`);

  const heavy = [];
  if (nextest && rust.size) heavy.push({ run: together(rust, packages, { small, heif }) });
  else
    for (const p of packages)
      if (rust.has(p))
        heavy.push(
          ...rust
            .get(p)
            .commands(p.name, { small, heif })
            .map((run) => ({ run })),
        );
  // Nextest leaves examples in comments out.
  if (nextest)
    for (const p of rust.keys())
      if (p.sources.some((f) => /^\s*\/\/[/!] ```(?!text|ignore)/m.test(read(f))))
        heavy.push({ run: ['cargo', 'test', '--locked', '-p', p.name, '--doc'] });
  if (bindings)
    notes.push(
      'Types in src/bindings come from Rust. Never edit them: cargo test --locked -p ff-core -p ff-broker --lib writes them.',
    );
  const tests = new Set();
  if (pageFiles.length) {
    const links = pageLinks(root, read);
    let further = 0;
    for (const file of pageFiles) {
      const near = nearestTests(file, links);
      near.tests.forEach((t) => tests.add(t.slice(page.length + 1)));
      further = Math.max(further, near.further);
      if (!near.tests.length && /\.(ts|vue|css)$/.test(file)) notes.push(`No page test reaches ${file}. Look at the screen.`);
    }
    if (further && tests.size <= 60)
      notes.push(
        `Up to ${further} more page tests reach these files through other screens. pnpm test runs them at the end of the job.`,
      );
    const cwd = page;
    // So many tests take as long as all of them.
    const list = tests.size > 60 ? [] : [...tests].sort();
    if (tests.size) heavy.push({ run: ['pnpm', 'exec', 'vitest', 'run', ...list, ...(small ? ['--maxWorkers=1'] : [])], cwd });
    heavy.push({ run: ['pnpm', 'exec', 'vue-tsc', '--noEmit'], cwd });
  }
  const light = [];
  // One package at a time, so unfinished work in another one does not stop these checks.
  if (written.size) light.push({ run: ['cargo', 'fmt', '--check', ...[...written].sort().flatMap((name) => ['-p', name])] });
  const styled = pageFiles.filter((f) => existsSync(join(root, f))).map((f) => f.slice(page.length + 1));
  if (styled.length) light.push({ run: ['pnpm', 'exec', 'prettier', '--check', ...styled], cwd: page });
  if (node.size) light.push({ run: ['node', '--test', ...[...node].sort()] });
  if (files.length) light.push({ run: ['node', 'scripts/rules.mjs'] });
  // A workflow starts the programs that were built last, so it is only named.
  for (const flow of [...flows].sort()) notes.push(`After cargo all and pnpm build: node tests/ui/run.mjs ${flow}`);
  if ([...rust.values()].some((c) => c.all || c.units.size))
    notes.push('Packages that use this code are tested at the end of the job: scripts/test.sh.');
  return { light, heavy, notes: [...new Set(notes)], flows: [...flows].sort() };
}

/**
 * Every file that differs from where this branch left `base`: committed, staged, unstaged and new ones. A renamed file
 * counts with both names, and a deleted one stays in the list. With `base` HEAD only what is not committed counts.
 */
export function changedFiles(root, base) {
  const git = (...args) =>
    execFileSync('git', args, { cwd: root, encoding: 'utf8', maxBuffer: 64 << 20, stdio: ['ignore', 'pipe', 'ignore'] });
  const tried = (...args) => {
    try {
      return git(...args).trim();
    } catch {
      return '';
    }
  };
  if (base && !tried('rev-parse', '--verify', '-q', `${base}^{commit}`)) throw new Error(`Git does not know ${base}.`);
  const from = base ?? ['origin/main', 'main'].find((name) => tried('rev-parse', '--verify', '-q', `${name}^{commit}`));
  let note = '';
  let start = from && tried('merge-base', from, 'HEAD');
  if (from && !start) {
    // A shallow copy ends before the two meet. Comparing with the other side itself can only add files.
    start = from;
    note = `The history here does not reach where this branch left ${from}. Newer files of ${from} count as changed too.`;
  } else if (!from) {
    start = 'HEAD';
    note = 'There is no main branch here to compare with. Only what is not committed was looked at.';
  }
  const list = (text) => text.split('\0').filter(Boolean);
  const files = [
    ...new Set([
      ...list(git('diff', '--name-only', '--no-renames', '--ignore-submodules', '-z', start)),
      // A file that was staged and then taken away again is in neither the working folder nor the last commit.
      ...list(git('diff', '--cached', '--name-only', '--no-renames', '--ignore-submodules', '-z', start)),
      ...list(git('ls-files', '--others', '--exclude-standard', '-z')),
    ]),
  ].sort();
  return { files, note };
}

const shown = ({ run, cwd }, heavy) => {
  const words = run.map((w) => (/^[\w@%+=:,./-]+$/.test(w) ? w : `'${w.replaceAll("'", `'\\''`)}'`)).join(' ');
  const up = cwd ? `${posix.relative(cwd, '.')}/` : '';
  return `${cwd ? `(cd ${cwd} && ` : ''}${heavy ? `bash ${up}scripts/heavy ` : ''}${words}${cwd ? ')' : ''}`;
};

function main() {
  const { values, positionals } = parseArgs({
    allowPositionals: true,
    options: { run: { type: 'boolean' }, base: { type: 'string' }, help: { type: 'boolean' } },
  });
  if (values.help) {
    console.log(
      'node scripts/affected.mjs [--run] [--base HEAD] [file …]\nWithout files it takes what changed since this branch left main. --base HEAD takes only what is not committed.',
    );
    return 0;
  }
  const root = resolve(dirname(process.argv[1]), '..');
  const { files, note } = positionals.length
    ? { files: positionals.map((f) => relative(root, resolve(f)).split(sep).join('/')) }
    : changedFiles(root, values.base);
  if (note) console.log(note);
  if (!files.length) {
    console.log('Nothing changed.');
    return 0;
  }
  const { light, heavy, notes } = affected(root, files, { nextest: hasNextest(), heif: hasHeif() });
  // Quick checks go first, so a slip in the layout does not wait for a build.
  const steps = [...light.map((s) => [s, false]), ...heavy.map((s) => [s, machine.shared])];
  console.log(`${files.length} changed ${files.length === 1 ? 'file' : 'files'}. Checks for them:\n`);
  for (const step of steps) console.log(`  ${shown(...step)}`);
  if (notes.length) console.log(`\n${notes.map((n) => `- ${n}`).join('\n')}`);
  if (!values.run) return 0;
  if (process.platform === 'win32') {
    console.error('\nOn Windows this only names the checks. Run them from the list above.');
    return 1;
  }
  for (const [step, queued] of steps) {
    console.log(`\n> ${shown(step, queued)}`);
    const [program, ...args] = queued ? ['bash', join(root, 'scripts/heavy'), ...step.run] : step.run;
    const { status, error } = spawnSync(program, args, { cwd: join(root, step.cwd ?? ''), stdio: 'inherit' });
    if (error || status) {
      console.error(`\nStopped at: ${shown(step, queued)}${error ? ` (${error.message})` : ''}`);
      return 1;
    }
  }
  console.log('\nThese checks passed. They are not the complete set for the end of a job.');
  return 0;
}
if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) process.exitCode = main();
