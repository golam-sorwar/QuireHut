// Chooses the systems that run the tests of a pull request, and whether the heavy steps beside them can be left out.
//
// Every uncertainty keeps all three systems and every step. Only a change that is proven to reach no
// platform-specific or architecture-specific code runs its tests on Linux alone.
import { lstatSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { readWorkspace, writing } from './ci-packages.mjs';

// Code that can behave differently on one system or processor. A crate that names any of it, or that builds
// native code, keeps every system.
const platform = new RegExp(
  [
    'target_os',
    'target_arch',
    'target_family',
    'target_vendor',
    'target_env',
    'target_endian',
    'target_pointer_width',
    'target_abi',
    'target_feature',
    '\\bunix\\b',
    '\\bwindows\\b',
    '\\bmacos\\b',
    'CARGO_CFG_',
    'cfg_attr',
    'std::os',
    'extern\\s+"',
    'global_asm!',
    'asm!',
    'is_x86_feature_detected!',
    'cfg\\s*\\(\\s*(?:all|any|not)?\\s*\\(?\\s*(?:unix|windows)',
  ].join('|'),
);

const within = (file, place) => file === place || file.startsWith(`${place}/`);
const website = (file) => file.startsWith('docs/') || writing.has(file);

function filesUnder(root, dir) {
  const found = [];
  for (const entry of readdirSync(join(root, dir), { recursive: true, withFileTypes: true })) {
    if (entry.isSymbolicLink()) throw new Error('the source tree contains a symbolic link');
    if (entry.isFile()) found.push(join(entry.parentPath, entry.name));
  }
  return found;
}

/** Whether a package, anywhere in its folder, names platform-specific code or builds native code. */
export function platformBound(root, dir) {
  for (const file of filesUnder(root, dir)) {
    const name = file.split('/').at(-1);
    if (name === 'build.rs' || /\.(?:c|cc|cpp|cxx|m|mm|h|hpp|s|asm|S)$/.test(name)) return true;
    if (!/\.(?:rs|toml)$/.test(name)) continue;
    if (platform.test(readFileSync(file, 'utf8'))) return true;
  }
  return false;
}

/**
 * The packages a selection reaches through its dependencies, including the selection itself.
 * A test of one package runs the code of everything that package depends on.
 */
function forwardClosure(packages, names) {
  const byName = new Map(packages.map((p) => [p.name, p]));
  const seen = new Set();
  const visit = (name) => {
    if (seen.has(name)) return;
    seen.add(name);
    for (const next of byName.get(name)?.needs ?? []) visit(next);
  };
  for (const name of names) visit(name);
  return seen;
}

/**
 * `os_targets` is `linux` or `all`, and `heavy` is `skip` only when the heavy non-Rust steps cannot be affected.
 * `files` are the changed paths, `scope` the result of the path selection, and `unsafe` says that the diff itself
 * holds a deletion, a mode change, a symbolic link, a submodule or another entry that is not a plain file.
 */
export function selectTargets(files, scope, root, { unsafe = false, full = false } = {}) {
  const all = { os_targets: 'all', heavy: 'run' };
  try {
    if (unsafe || full) return all;
    if (scope.route === 'frontend' || scope.route === 'frontend-tests') {
      // Preflight has built, tested and checked the frontend on Ubuntu for this commit.
      return scope.packages === 'none' ? { os_targets: 'linux', heavy: 'run' } : all;
    }
    if (scope.route !== 'full' || scope.app !== true) return all;
    if (!/^(?:ff-[a-z0-9-]+|quirehut-desktop)(?: (?:ff-[a-z0-9-]+|quirehut-desktop))*$/.test(scope.packages)) return all;
    const code = files.filter((file) => !website(file));
    if (!code.length || code.length > 40) return all;
    const packages = readWorkspace(root);
    // Only Rust sources and tests of crates. Anything else can reach the programs, the engines or the installers.
    if (!code.every((file) => packages.some((p) => p.dir.startsWith('crates/') && within(file, p.dir)) && /\.rs$/.test(file)))
      return all;
    for (const file of files) if (!lstatSync(join(root, file), { throwIfNoEntry: false })?.isFile()) return all;

    const chosen = scope.packages.split(' ');
    const reached = forwardClosure(packages, chosen);
    for (const name of reached) {
      const p = packages.find((q) => q.name === name);
      if (!p || platformBound(root, p.dir)) return all;
    }
    // A shared crate is one that another package depends on. Its sources stay on every system; only its own
    // tests, which no other package compiles, may run on Linux alone.
    const shared = new Set(packages.flatMap((p) => [...p.needs]));
    for (const file of code) {
      const owner = packages.find((p) => within(file, p.dir));
      const test = within(file, `${owner.dir}/tests`);
      if (!test && shared.has(owner.name)) return all;
      if (!test && !within(file, `${owner.dir}/src`)) return all;
    }
    return { os_targets: 'linux', heavy: 'skip' };
  } catch {
    return all;
  }
}
