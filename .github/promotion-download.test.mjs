import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';

const download = readFileSync('.github/workflows/release.yml', 'utf8')
  .split('      - name: Download exact installer artifacts from the accepted draft run')[1]
  .split('        run: |\n')[1]
  .split('\n      - name:')[0]
  .replace(/^ {10}/gm, '');

function promote(t, scenario) {
  const cwd = mkdtempSync(join(tmpdir(), 'draft & artifacts '));
  t.after(() => rmSync(cwd, { force: true, recursive: true }));
  for (const file of ['.github/download-asset.mjs', 'scripts/download.mjs']) {
    mkdirSync(join(cwd, dirname(file)));
    copyFileSync(file, join(cwd, file));
  }
  const artifacts = ['media-source', 'linux-x64', 'macos-apple-silicon', 'macos-intel', 'windows-x64']
    .map((name, i) => ({ id: i + 1, name: 'installer-' + name, expired: false }));
  writeFileSync(join(cwd, 'list.json'), JSON.stringify({ total_count: artifacts.length, artifacts }));
  writeFileSync(join(cwd, 'gh'), `#!/bin/bash
set -eu
if [[ "$*" == 'api repos/golam-sorwar/QuireHut/actions/runs/99/artifacts?per_page=100' ]]; then
  cat list.json
  exit 0
fi
[[ "$1" == api ]]
shift
if [[ "$1" == --allow-escape-sequences ]]; then shift; fi
# GitHub refuses a request for bytes here and answers the ordinary request with the archive.
[[ "$1" == -H ]]
if [[ "$2" == 'Accept: application/octet-stream' ]]; then echo 'gh: Unsupported Accept header (HTTP 415)' >&2; exit 1; fi
[[ "$2" == 'Accept: application/vnd.github+json' ]]
shift 2
[[ $# == 1 && "$1" =~ ^repos/golam-sorwar/QuireHut/actions/artifacts/([1-5])/zip$ ]]
id=\${BASH_REMATCH[1]}
echo "$id" >> reads
if [[ "$SCENARIO" == missing ]]; then echo 'HTTP 404: Not Found' >&2; exit 1; fi
if [[ "$SCENARIO" == reset && $(wc -l < reads) -eq 1 ]]; then
  printf 'partial'
  echo 'read tcp: connection reset by peer' >&2
  exit 1
fi
if [[ "$SCENARIO" == unsafe ]]; then id=../escape; fi
python3 - "$id" <<'PY'
import sys, zipfile
with zipfile.ZipFile(sys.stdout.buffer, 'w') as archive:
    archive.writestr(sys.argv[1], 'data')
PY
`, { mode: 0o700 });
  const result = spawnSync('bash', ['-euc', download], {
    cwd,
    encoding: 'utf8',
    env: {
      HOME: cwd,
      PATH: cwd + ':' + process.env.PATH,
      PROMOTE_RUN_ID: '99',
      GITHUB_REPOSITORY: 'golam-sorwar/QuireHut',
      SCENARIO: scenario,
    },
  });
  assert.ok(readdirSync(cwd).includes('reads'), result.stderr);
  const reads = readFileSync(join(cwd, 'reads'), 'utf8').trim().split('\n');
  return { ...result, reads, files: readdirSync(join(cwd, 'all')).sort() };
}

test('an interrupted artifact download resumes the promotion checks from the same artifact ID', (t) => {
  const result = promote(t, 'reset');
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(result.reads, ['1', '1', '2', '3', '4', '5']);
  assert.deepEqual(result.files, ['1', '2', '3', '4', '5']);
});

test('missing artifacts and unsafe archive paths stop promotion without another download', (t) => {
  for (const scenario of ['missing', 'unsafe']) {
    const result = promote(t, scenario);
    assert.notEqual(result.status, 0);
    if (scenario === 'unsafe') assert.match(result.stderr, /Unexpected path in artifact/);
    assert.deepEqual(result.reads, ['1']);
    assert.deepEqual(result.files, []);
  }
});
