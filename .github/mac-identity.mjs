// Optional identity for the owner’s Mac builds. No key material goes into the checkout.
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash, randomBytes, X509Certificate } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const pinFile = 'packaging/mac-identity.sha256';
const git = (...args) => execFileSync('git', args, { encoding: 'utf8' }).trim();

export function pin(text) {
  if (text == null) return '';
  const digest = text.trim().toLowerCase();
  if (!/^[a-f0-9]{64}$/.test(digest)) throw Error('Expected one SHA-256 certificate fingerprint.');
  return digest;
}

export function checkConfig(previous, current, key, password, developer) {
  if (previous && previous !== current) throw Error('The previous Mac release used a different identity.');
  if (Boolean(key) !== Boolean(password) || Boolean(key) !== Boolean(current))
    throw Error('Incomplete Mac identity. Check the release fingerprint and both secrets.');
  if (key && developer) throw Error('Choose a single Mac signing method.');
}

export function verifyLeaf(der, expected) {
  if (createHash('sha256').update(der).digest('hex') !== expected) throw Error('Unexpected Mac signing certificate.');
}

function at(ref) {
  if (!git('ls-tree', '--name-only', ref, '--', pinFile)) return '';
  return pin(git('show', ref + ':' + pinFile));
}

// The security CLI can include arguments in errors. Never propagate its diagnostics.
function security(...args) {
  const result = spawnSync('/usr/bin/security', args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] });
  if (result.status !== 0) throw Error('The runner could not prepare the temporary signing keychain.');
  return result.stdout.trim();
}

function build() {
  const { QH_MAC_P12: key, QH_MAC_PASSWORD: password, RUNNER_TEMP: tmp } = process.env;
  delete process.env.QH_MAC_P12;
  delete process.env.QH_MAC_PASSWORD;
  if (process.platform !== 'darwin' || !tmp || process.env.GITHUB_REF !== 'refs/heads/main' || process.env.QH_ENVIRONMENT !== 'github-hosted')
    throw Error('Only for hosted Mac release jobs on main.');
  if (git('rev-parse', '--is-shallow-repository') !== 'false') throw Error('Missing release history.');
  const latest = git('tag', '--merged', 'HEAD', '--sort=-version:refname').split('\n').find(t => /^v\d+\.\d+\.\d+$/.test(t));
  const expected = at('HEAD');
  checkConfig(latest && at(latest), expected, key, password, process.env.APPLE_CERTIFICATE);
  const pack = () => execFileSync(process.execPath, ['scripts/package.mjs'], { stdio: 'inherit' });
  if (!key) return pack();

  const dir = mkdtempSync(join(tmp, 'qh-mac-'));
  const chain = join(dir, 'build.keychain-db');
  const file = join(dir, 'identity.p12');
  const token = randomBytes(32).toString('hex');
  const old = security('list-keychains', '-d', 'user').split('\n').map(line => line.trim().replace(/^"|"$/g, '')).filter(Boolean);
  let created = false;
  try {
    writeFileSync(file, Buffer.from(key, 'base64'), { flag: 'wx', mode: 0o600 });
    security('create-keychain', '-p', token, chain);
    created = true;
    security('unlock-keychain', '-p', token, chain);
    security('import', file, '-k', chain, '-P', password, '-T', '/usr/bin/codesign');
    rmSync(file);
    security('set-key-partition-list', '-S', 'apple-tool:,apple:,codesign:', '-s', '-k', token, chain);
    const leaf = new X509Certificate(security('find-certificate', '-p', chain));
    verifyLeaf(leaf.raw, expected);
    security('list-keychains', '-d', 'user', '-s', chain, ...old);
    // codesign takes a keychain selector. Trust is established by the SHA-256 pin.
    process.env.APPLE_SIGNING_IDENTITY = leaf.fingerprint.replaceAll(':', '');
    pack();
    const prefix = join(dir, 'leaf');
    execFileSync('/usr/bin/codesign', ['-d', '--extract-certificates', prefix, 'target/release/bundle/macos/QuireHut.app']);
    verifyLeaf(readFileSync(prefix + '0'), expected);
  } finally {
    try {
      if (created) {
        security('list-keychains', '-d', 'user', '-s', ...old);
        security('delete-keychain', chain);
      }
    } finally {
      rmSync(dir, { force: true, recursive: true });
    }
  }
}

if (import.meta.main) build();
