#!/usr/bin/env node
// Names the narrowest local checks for the files you changed: `node scripts/affected.mjs`. With --run it also runs them.
// It is a help while you work, never evidence for a release, and it does not decide what CI runs.
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { totalmem } from 'node:os';
import { dirname, join, posix, relative, resolve, sep } from 'node:path';
import { pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';

const escaped = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
const page = 'apps/desktop';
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
  commands(name, threads, { nextest = false } = {}) {
    // Only ff-worker defines the heif feature; Cargo refuses it on other packages.
    const features = name === 'ff-worker' ? ['--features', 'ff-worker/heif'] : [];
    const cargoTest = ['cargo', 'test', '--locked', '-p', name, ...features];
    const run = nextest
      ? ['cargo', 'nextest', 'run', '--config-file', '.github/nextest.toml', '--locked', '-p', name, ...features]
      : cargoTest;
    const threadFlag = nextest && threads ? [threads] : [];
    const cargoThread = !nextest && threads ? [threads] : [];
    if (this.all) {
      const rest = cargoThread;
      const list = [[...run, ...threadFlag, ...(rest.length ? ['--', ...rest] : [])]];
      if (nextest) list.push([...cargoTest, '--doc']);
      return list;
    }
    const list = [];
    for (const [flag, filters] of this.units) {
      // A filter that is part of another one adds nothing.
      const kept = filters.has('')
        ? []
        : [...filters].filter((f) => ![...filters].some((g) => g !== f && f.startsWith(g))).sort();
      const rest = [...kept, ...cargoThread];
      list.push([...run, ...flag.split(' '), ...threadFlag, ...(rest.length ? ['--', ...rest] : [])]);
      if (nextest && flag === '--lib') list.push([...cargoTest, '--doc']);
    }
    if (this.suites.size) {
      const rest = cargoThread;
      list.push([
        ...run,
        ...[...this.suites].sort().flatMap((s) => ['--test', s]),
        ...threadFlag,
        ...(rest.length ? ['--', ...rest] : []),
      ]);
    }
    return list;
  }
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

export function affected(root, files, { small = totalmem() < 16 * 2 ** 30, nextest = false, flows: runFlows = false } = {}) {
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
    // Some Rust tests read documents, fixtures and files of the page.
    for (const q of packages)
      for (const s of q.sources.filter((f) => /\.\.\//.test(read(f)) && named.test(read(f))))
        chooseRust(s, q, read, forPackage(q));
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
      if (nodeTests.includes(file)) node.add(file);
      for (const t of nodeTests) if (named.test(read(t))) node.add(t);
    }
  }

  const heavy = [];
  const threads = small ? '--test-threads=1' : '';
  for (const p of packages)
    if (rust.has(p))
      heavy.push(
        ...rust
          .get(p)
          .commands(p.name, threads, { nextest })
          .map((run) => ({ run })),
      );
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
  // A workflow starts the programs that were built last; --flows opts into running them directly.
  if (flows.size && runFlows) {
    for (const flow of [...flows].sort()) heavy.push({ run: ['node', 'tests/ui/run.mjs', flow] });
    notes.push('Browser workflows start the last built programs. Run cargo all and pnpm build first if they changed.');
  } else {
    for (const flow of [...flows].sort()) notes.push(`After cargo all and pnpm build: node tests/ui/run.mjs ${flow}`);
  }
  if ([...rust.values()].some((c) => c.all || c.units.size))
    notes.push('Packages that use this code are tested at the end of the job: scripts/test.sh.');
  return { light, heavy, notes: [...new Set(notes)] };
}

export function changedFiles(root, base) {
  const git = (...args) =>
    execFileSync('git', args, { cwd: root, encoding: 'utf8', maxBuffer: 64 << 20 })
      .split('\0')
      .filter(Boolean);
  const from = base ? execFileSync('git', ['merge-base', base, 'HEAD'], { cwd: root, encoding: 'utf8' }).trim() : 'HEAD';
  return [
    ...new Set([
      ...git('diff', '--name-only', '--no-renames', '-z', from),
      ...git('ls-files', '--others', '--exclude-standard', '-z'),
    ]),
  ].sort();
}

const shown = ({ run, cwd }, heavy) => {
  const words = run.map((w) => (/^[\w@%+=:,./-]+$/.test(w) ? w : `'${w.replaceAll("'", `'\\''`)}'`)).join(' ');
  const up = cwd ? `${posix.relative(cwd, '.')}/` : '';
  return `${cwd ? `(cd ${cwd} && ` : ''}${heavy ? `bash ${up}scripts/heavy ` : ''}${words}${cwd ? ')' : ''}`;
};

function main() {
  const { values, positionals } = parseArgs({
    allowPositionals: true,
    options: {
      run: { type: 'boolean' },
      flows: { type: 'boolean' },
      base: { type: 'string' },
      help: { type: 'boolean' },
    },
  });
  if (values.help) {
    console.log(
      'node scripts/affected.mjs [--run] [--flows] [--base main] [file …]\nWithout files it takes what Git says you changed.',
    );
    return 0;
  }
  const root = resolve(dirname(process.argv[1]), '..');
  const files = positionals.length
    ? positionals.map((f) => relative(root, resolve(f)).split(sep).join('/'))
    : changedFiles(root, values.base);
  if (!files.length) {
    console.log('Nothing changed.');
    return 0;
  }
  const nextest = spawnSync('cargo', ['nextest', '--version'], { stdio: 'ignore' }).status === 0;
  const { light, heavy, notes } = affected(root, files, { nextest, flows: Boolean(values.flows) });
  // Quick checks go first, so a slip in the layout does not wait for a build.
  const steps = [...light.map((s) => [s, false]), ...heavy.map((s) => [s, process.platform !== 'win32'])];
  console.log(`${files.length} changed ${files.length === 1 ? 'file' : 'files'}. Checks for them:\n`);
  for (const step of steps) console.log(`  ${shown(...step)}`);
  if (notes.length) console.log(`\n${notes.map((n) => `- ${n}`).join('\n')}`);
  if (!values.run) return 0;
  if (process.platform === 'win32') {
    console.error('\nOn Windows this only names the checks. Run them from the list above.');
    return 1;
  }
  const env = { ...process.env };
  if (totalmem() < 16 * 2 ** 30) env.CARGO_BUILD_JOBS ??= '1';
  for (const [step, queued] of steps) {
    console.log(`\n> ${shown(step, queued)}`);
    const [program, ...args] = queued ? ['bash', join(root, 'scripts/heavy'), ...step.run] : step.run;
    const { status, error } = spawnSync(program, args, { cwd: join(root, step.cwd ?? ''), env, stdio: 'inherit' });
    if (error || status) {
      console.error(`\nStopped at: ${shown(step, queued)}${error ? ` (${error.message})` : ''}`);
      return 1;
    }
  }
  console.log('\nThese checks passed. They are not the complete set for the end of a job.');
  return 0;
}
if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) process.exitCode = main();
