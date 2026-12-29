import { test } from 'node:test';
import { AssertionError, deepEqual, equal, fail, match, notEqual, ok, rejects, throws } from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, dirname, join } from 'node:path';
import { github, outcome, prepare, releaseState, requiredJobs } from './prepare-release.mjs';
import { planRetry } from './ci-recover.mjs';
import { checkJobs } from './verify-release.mjs';

const version = JSON.parse(readFileSync('apps/desktop/package.json')).version;
const sha = 'a'.repeat(40);
const digest = 'b'.repeat(64);
const repo = 'golam-sorwar/QuireHut';
const evidence = {
  promote_run_id: '2',
  promote_run_attempt: '1',
  promote_draft_id: '4',
  promote_sha: sha,
  promote_manifest_sha256: digest,
};

// Exercise the controller against the same REST objects it uses on the runner.
function fixture() {
  const calls = [],
    runs = [],
    checks = [];
  const env = {
    GITHUB_EVENT_NAME: 'workflow_dispatch',
    GITHUB_ACTOR: 'golam-sorwar',
    GITHUB_TRIGGERING_ACTOR: 'golam-sorwar',
    GITHUB_RUN_ID: '99',
    GITHUB_RUN_ATTEMPT: '1',
    GITHUB_SHA: sha,
    GITHUB_REF: 'refs/heads/main',
    GITHUB_REPOSITORY: repo,
    RELEASE_VERSION: version,
    AUTHORIZE_PUBLICATION: 'true',
  };
  const state = { sha, calls, runs, checks, env, artifacts: [], reported: [], failures: new Map() };
  function add(id) {
    const run = {
      id,
      status: 'completed',
      conclusion: 'success',
      run_attempt: 1,
      repository: { full_name: repo },
      path: '.github/workflows/' + (id === 1 ? 'ci' : 'release') + '.yml',
      head_branch: 'main',
      head_sha: sha,
      event: 'workflow_dispatch',
      head_repository: { full_name: repo },
      actor: { login: 'github-actions[bot]' },
      triggering_actor: { login: 'github-actions[bot]' },
      display_title: id === 1 ? 'Production CI at ' + sha : id === 2 ? 'Prepare private draft' : 'Promote draft 4',
    };
    runs.unshift(run);
    if (id === 2)
      state.release = {
        id: 4,
        tag_name: 'v' + version,
        draft: true,
        target_commitish: sha,
        assets: [{ name: 'SHA256SUMS.txt', digest: 'sha256:' + digest }],
      };
    if (id === 3) state.release.draft = false;
    return run;
  }
  state.add = add;
  function get(path, timeout) {
    state.observe?.(path, timeout);
    if (path === 'commits/main') return { sha: state.sha };
    if (path.startsWith('releases?')) return state.release ? [state.release] : [];
    if (path === 'actions/workflows/ci.yml' || path === 'actions/workflows/release.yml')
      return { path: path.replace('actions/', '.github/'), state: state.targetState ?? 'active' };
    if (path === 'actions/workflows/prepare-release.yml')
      return { path: '.github/workflows/prepare-release.yml', state: state.controllerState ?? 'active' };
    if (path.startsWith('actions/workflows/')) {
      const workflow_runs = runs.filter((r) => path.includes(r.path.split('/').pop()));
      return { workflow_runs, total_count: workflow_runs.length };
    }
    if (path.includes('/artifacts?')) return { artifacts: state.artifacts, total_count: state.artifacts.length };
    if (path.includes('/annotations?'))
      return [
        {
          annotation_level: 'failure',
          path: '.github',
          message: 'The job was not acquired by Runner of type hosted even after multiple attempts',
        },
      ];
    const id = Number(path.split('/')[2]);
    if (id === Number(env.GITHUB_RUN_ID))
      return {
        id,
        status: 'in_progress',
        run_attempt: 1,
        repository: { full_name: repo },
        head_repository: { full_name: repo },
        head_sha: sha,
        event: 'workflow_dispatch',
        head_branch: 'main',
        path: '.github/workflows/prepare-release.yml',
        actor: { login: env.GITHUB_ACTOR },
        triggering_actor: { login: env.GITHUB_TRIGGERING_ACTOR },
        display_title: 'Prepare v' + version + ' / publish ' + env.AUTHORIZE_PUBLICATION,
        ...state.controller,
      };
    const r = runs.find((x) => x.id === id);
    if (!r) fail('Unknown call ' + path);
    if (!path.includes('/jobs?')) return structuredClone(r);
    const names = id === 1 ? [...requiredJobs('ci'), 'scope', 'website / verify'] : [...requiredJobs('draft'), 'publish'];
    const jobs = names.map((name, i) => ({
      name,
      id: i + 10,
      run_id: id,
      run_attempt: r.run_attempt,
      head_sha: sha,
      status: 'completed',
      steps: [],
      conclusion: (id === 2 && name === 'publish') || (id === 3 && !['plan', 'publish'].includes(name)) ? 'skipped' : 'success',
    }));
    if (r.conclusion === 'failure' && id === 2) {
      jobs[2].runner_id = 0;
      jobs[2].conclusion = 'cancelled';
      jobs.find((j) => j.name === 'draft').conclusion = 'skipped';
    }
    state.edit?.(jobs, id);
    return { jobs, total_count: jobs.length };
  }
  function post(path, body) {
    calls.push({ path, ...body });
    if (path.endsWith('/cancel')) {
      if (state.refuseCancel) throw new Error('HTTP 409');
      Object.assign(
        runs.find((r) => r.id === Number(path.split('/')[2])),
        { status: 'completed', conclusion: 'cancelled' },
      );
      return {};
    }
    if (path.endsWith('/rerun') || path.endsWith('/rerun-failed-jobs')) {
      // A request for a job does not name its run. A test that repeats CI says which run it means.
      const named = path.match(/^actions\/runs\/(\d+)\/rerun-failed-jobs$/)?.[1];
      const run = named ? runs.find((r) => r.id === Number(named)) : (state.rerunOf?.(path) ?? runs[0]);
      run.run_attempt++;
      run.conclusion = 'success';
      if (run.id !== 1) state.release = state.saved;
      state.afterRerun?.(run);
      return;
    }
    const run = add(path.includes('ci.yml') ? 1 : body.inputs.publish === 'true' ? 3 : 2);
    state.afterDispatch?.(run);
    return state.answer ? state.answer(run) : { workflow_run_id: run.id };
  }
  state.execute = () =>
    prepare(env, {
      get,
      post,
      failures: state.failures,
      wait: (ms) => state.wait?.(ms),
      report: (line) => state.reported.push(line),
      checkDraft: () => {},
      planRetry,
      random: () => 0.5,
      verify: (options) => {
        checks.push(options);
        return state.proof?.(options) ?? { ...evidence, promote_run_attempt: String(runs.find((r) => r.id === 2).run_attempt) };
      },
    });
  return state;
}

test('one dispatch builds once and promotes only the exact independently verified private draft', async () => {
  const f = fixture();
  equal((await f.execute()).public, true);
  deepEqual(
    f.calls.map((c) => c.inputs),
    [
      { expected_sha: sha },
      { draft: 'true', publish: 'false', expected_sha: sha, ci_run: '1', controller: '99' },
      { publish: 'true', draft: 'false', ...evidence, controller: '99' },
    ],
  );
  deepEqual(
    f.checks.map((o) => [o.public, o.manifest]),
    [
      [false, digest],
      [true, digest],
    ],
  );
  f.env.GITHUB_RUN_ATTEMPT = '2';
  equal((await f.execute()).public, true);
  equal(f.calls.length, 3);
  equal(f.checks.length, 3);
});

for (const [id, label] of [
  [2, 'draft'],
  [3, 'promotion'],
]) {
  function dispatched() {
    const f = fixture();
    f.add(1);
    if (id === 3) f.add(2);
    else f.env.AUTHORIZE_PUBLICATION = 'false';
    return f;
  }

  test('a late ' + label + ' title is checked on the same dispatch before accepting the result', async () => {
    const f = dispatched();
    const replies = [undefined, null, '', 'release'];
    f.afterDispatch = (run) => {
      const expected = run.display_title;
      run.display_title = replies.shift();
      f.wait = () => {
        run.display_title = replies.length ? replies.shift() : expected;
      };
    };
    equal((await f.execute()).public, id === 3);
    equal(replies.length, 0);
    equal(f.calls.length, 1);
  });

  test('a missing ' + label + ' title times out after two minutes without replaying the dispatch', async () => {
    const f = dispatched();
    let elapsed = 0;
    f.afterDispatch = (run) => {
      run.display_title = 'release';
    };
    f.wait = (ms) => {
      elapsed += ms;
      if (ms <= 0 || elapsed > 120000) fail('Waited beyond the two-minute bound');
    };
    await rejects(f.execute(), /Timed out waiting for the release operation/);
    equal(elapsed, 120000);
    equal(f.calls.length, 1);
  });

  test('a different ' + label + ' operation or identity fails immediately even while the title is pending', async () => {
    for (const [change, problem] of [
      [{ display_title: 'Try installers' }, /Unexpected release operation/],
      [{ display_title: 'Promote draft 40', name: 'Promote draft 40' }, /Unexpected release operation/],
      [{ actor: { login: 'other' } }, /actor or attempt/],
      [{ triggering_actor: { login: 'other' } }, /actor or attempt/],
      [{ run_attempt: 2 }, /actor or attempt/],
      [{ head_branch: 'work/other' }, /Unexpected workflow run/],
      [{ head_sha: 'f'.repeat(40) }, /Unexpected workflow run/],
      [{ path: '.github/workflows/ci.yml' }, /Unexpected workflow run/],
    ]) {
      const f = dispatched();
      f.afterDispatch = (run) => Object.assign(run, { display_title: '' }, change);
      f.wait = () => fail('An unexpected operation or identity must stop immediately');
      await rejects(f.execute(), problem);
      equal(f.calls.length, 1);
    }
  });
}

test('a missing operation title in completed release history cannot allow a second promotion', async () => {
  const f = fixture();
  f.add(1);
  f.add(2);
  const previous = f.add(3);
  previous.id = 8;
  previous.conclusion = 'failure';
  previous.display_title = 'release';
  f.release.draft = true;
  await rejects(f.execute(), /Incomplete release history/);
  equal(f.calls.length, 0);
});

test('the two minutes for a title include time spent waiting for the server', async (t) => {
  const f = fixture();
  f.add(1);
  f.add(2);
  let now = 0;
  t.mock.method(Date, 'now', () => now);
  f.afterDispatch = (run) => {
    run.display_title = '';
  };
  f.wait = () => {
    if (now) fail('Polled beyond the deadline');
    now = 120001;
  };
  await rejects(f.execute(), /Timed out waiting for the release operation/);
  equal(f.calls.length, 1);
});

test('a delayed title lookup cannot spend another full request timeout after 119 seconds', async (t) => {
  const f = fixture();
  f.add(1);
  f.add(2);
  let now = 0;
  t.mock.method(Date, 'now', () => now);
  f.afterDispatch = (run) => {
    run.display_title = '';
  };
  f.observe = (path, timeout) => {
    if (path === 'actions/runs/3' && now) equal(timeout, 1000);
  };
  f.wait = () => {
    now = now ? 120001 : 119000;
  };
  await rejects(f.execute(), /Timed out waiting for the release operation/);
  equal(f.calls.length, 1);
});

test('a later owner dispatch can publish a verified private draft without building again', async () => {
  const f = fixture();
  f.add(1).run_attempt = 3;
  f.env.AUTHORIZE_PUBLICATION = 'false';
  equal((await f.execute()).public, false);
  equal((await f.execute()).public, false);
  f.env.AUTHORIZE_PUBLICATION = 'true';
  equal((await f.execute()).public, true);
  deepEqual(
    f.calls.map((c) => c.inputs.draft),
    ['true', 'false'],
  );
});

test('changed main, stale version, non-owner, implicit consent and unauthorised reruns cannot start work', async () => {
  for (const change of [
    { GITHUB_ACTOR: 'other' },
    { GITHUB_TRIGGERING_ACTOR: 'other' },
    { GITHUB_EVENT_NAME: 'push' },
    { AUTHORIZE_PUBLICATION: '' },
    { RELEASE_VERSION: 'v' + version },
    { GITHUB_SHA: 'f'.repeat(40) },
    { GITHUB_REF: 'refs/heads/other' },
    { GITHUB_RUN_ATTEMPT: '2' },
  ]) {
    const f = fixture();
    Object.assign(f.env, change);
    await rejects(f.execute());
    equal(f.calls.length, 0);
  }
});

test('a mixed, failed, cancelled or incomplete CI run cannot start a draft', async () => {
  for (const issue of ['failure', 'cancelled', 'missing', 'mixed']) {
    const f = fixture();
    const run = f.add(1);
    if (issue === 'missing') f.edit = (jobs) => jobs.shift();
    else if (issue === 'mixed') f.edit = (jobs) => jobs[1].run_attempt++;
    else run.conclusion = issue;
    await rejects(f.execute());
    equal(f.calls.length, 0);
  }
});

test('a changed main, failed verifier, different attempt or manifest prevents promotion', async () => {
  for (const issue of ['main', 'signature', 'expired', 'attempt', 'digest']) {
    const f = fixture();
    f.add(1);
    const run = f.add(2);
    f.proof = () => {
      if (issue === 'main') f.sha = 'e'.repeat(40);
      if (issue === 'signature' || issue === 'expired') throw new Error(issue);
      if (issue === 'attempt') run.run_attempt++;
      return issue === 'digest' ? { ...evidence, promote_manifest_sha256: '0'.repeat(64) } : evidence;
    };
    await rejects(f.execute());
    equal(f.calls.length, 0);
  }
});

test('a newly dispatched draft or promotion can acquire its title without a second dispatch', async () => {
  const f = fixture();
  f.add(1);
  const titles = [];
  f.afterDispatch = (run) => {
    titles.push(run.display_title);
    run.display_title = 'release';
    run.status = 'queued';
    run.conclusion = null;
  };
  f.wait = () => {
    const run = f.runs[0];
    run.display_title = titles.at(-1);
    run.status = 'completed';
    run.conclusion = 'success';
  };
  equal((await f.execute()).public, true);
  deepEqual(titles, ['Prepare private draft', 'Promote draft 4']);
  equal(f.calls.length, 2);
});

test('missing or contradictory release titles never count as a matching operation', async () => {
  const never = /Timed out waiting for the release operation/;
  for (const [status, title, reads, problem] of [
    ['completed', 'release', 24, never],
    ['queued', 'Try installers', 0, /Unexpected release operation/],
    ['queued', '', 24, never],
    ['in_progress', 'release', 24, never],
  ]) {
    const f = fixture();
    f.add(1);
    let waited = 0,
      elapsed = 0;
    f.afterDispatch = (run) => {
      run.display_title = title;
      run.status = status;
    };
    f.wait = (ms) => {
      elapsed += ms;
      if (++waited > 24 || elapsed > 120000) fail('Did not stop polling a contradictory title');
    };
    await rejects(f.execute(), problem);
    equal(f.calls.length, 1);
    equal(f.checks.length, 0);
    equal(waited, reads);
  }
});

test('a promotion failure stops immediately with no automatic retry', async () => {
  const f = fixture();
  f.add(1);
  f.add(2);
  f.afterDispatch = (run) => {
    run.conclusion = 'failure';
  };
  await rejects(f.execute(), /No automatic replay/);
  equal(f.calls.length, 1);
});

test('a confirmed capacity failure retries only the affected draft job before any write', async () => {
  for (const collision of [false, true]) {
    const f = fixture();
    f.add(1);
    f.afterDispatch = (run) => {
      if (run.id !== 2) return;
      run.conclusion = 'failure';
      f.saved = f.release;
      delete f.release;
    };
    f.artifacts.push({ name: 'tried-linux-x64-attempt-1', expired: false, size_in_bytes: 10 });
    f.artifacts.push({ name: 'engine-log-linux-x64-attempt-1', expired: false, size_in_bytes: 10 });
    if (collision) {
      f.artifacts.push({ name: 'installer-linux-x64', expired: false, size_in_bytes: 10 });
      await rejects(f.execute(), /colliding artifact/);
      equal(f.calls.length, 1);
    } else {
      equal((await f.execute()).public, true);
      equal(f.calls[1].path, 'actions/jobs/12/rerun');
      equal(f.calls[2].inputs.promote_run_attempt, '2');
    }
  }
});

test('another owner dispatch cannot replay an earlier promotion even if the draft remains private', async () => {
  for (const conclusion of ['failure', 'cancelled']) {
    const f = fixture();
    f.add(1);
    f.add(2);
    f.afterDispatch = (run) => {
      run.conclusion = conclusion;
      f.release.draft = true;
    };
    await rejects(f.execute(), /No automatic replay/);
    f.env.GITHUB_RUN_ID = '100';
    await rejects(f.execute(), /already attempted/);
    equal(f.calls.length, 1);
  }
});

test('a different draft ID does not block the first authorised promotion of this draft', async () => {
  const f = fixture();
  f.add(1);
  f.add(2).run_attempt = 2;
  const previous = f.add(3);
  previous.id = 8;
  previous.conclusion = 'failure';
  previous.display_title = 'Promote draft 40';
  f.release.draft = true;
  equal((await f.execute()).public, true);
  equal(f.calls.length, 1);
  equal(f.calls[0].inputs.promote_run_attempt, '2');
});

test('stale controller ownership, authorisation or CI evidence prevents promotion', async () => {
  for (const change of [
    { status: 'completed' },
    { actor: { login: 'other' } },
    { run_attempt: 2 },
    { display_title: 'Prepare v' + version + ' / publish false' },
    null,
  ]) {
    const f = fixture();
    const ci = f.add(1);
    f.add(2);
    f.proof = () => {
      if (change) f.controller = change;
      else ci.run_attempt++;
      return evidence;
    };
    await rejects(f.execute(), /owner dispatch|Production evidence/);
    equal(f.calls.length, 0);
  }
});

test('a changed conclusion during backoff cannot start a retry', async () => {
  const f = fixture();
  f.add(1);
  f.afterDispatch = (run) => {
    run.conclusion = 'failure';
    delete f.release;
    f.wait = () => {
      run.conclusion = 'cancelled';
    };
  };
  await rejects(f.execute(), /Recovery eligibility changed/);
  equal(f.calls.length, 1);
});

test('draft recovery cannot rerun a job after the release operation or actor changes', async () => {
  for (const change of [{ display_title: 'Promote draft 4' }, { triggering_actor: { login: 'other' } }]) {
    const f = fixture();
    f.add(1);
    f.afterDispatch = (run) => {
      run.conclusion = 'failure';
      delete f.release;
      f.wait = () => Object.assign(run, change);
    };
    await rejects(f.execute(), /Unexpected release|Recovery eligibility changed/);
    equal(f.calls.length, 1);
  }
});

test('a Windows retry reuses its upstream media but cannot replace an installer', async () => {
  for (const collision of [false, true]) {
    const f = fixture();
    f.add(1);
    f.artifacts.push({ name: 'media-windows-x64', expired: false, size_in_bytes: 10 });
    if (collision) f.artifacts.push({ name: 'installer-windows-x64', expired: false, size_in_bytes: 10 });
    f.afterDispatch = (run) => {
      if (run.id !== 2) return;
      run.conclusion = 'failure';
      f.saved = f.release;
      delete f.release;
    };
    f.edit = (jobs, id) => {
      if (id !== 2 || jobs[2].conclusion !== 'cancelled') return;
      jobs[2].conclusion = 'success';
      const target = jobs.find((job) => job.name.startsWith('build-windows'));
      target.conclusion = 'cancelled';
      target.runner_id = 0;
    };
    if (collision) await rejects(f.execute(), /colliding artifact/);
    else {
      equal((await f.execute()).public, true);
      equal(f.calls[1].path, 'actions/jobs/15/rerun');
    }
  }
});

test('the list of required CI jobs has eight names and a shorter list stops the release', (t) => {
  const names = requiredJobs('ci');
  deepEqual(names, [
    'CI result',
    'preflight',
    'lint (ubuntu-24.04, --features ff-worker/heif)',
    'lint (windows-2022)',
    'test (ubuntu-24.04, true, linux-x64)',
    'browser (ubuntu-24.04)',
    'test (macos-15, false, macos-apple-silicon)',
    'test (windows-2022, false)',
  ]);
  const cwd = mkdtempSync(join(tmpdir(), 'gates-'));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  mkdirSync(join(cwd, 'scripts'));
  const gates = readFileSync('scripts/publish.sh', 'utf8');
  const count = (text) => {
    writeFileSync(join(cwd, 'scripts/publish.sh'), text);
    const program =
      "import { requiredJobs } from '" +
      import.meta.resolve('./prepare-release.mjs') +
      "'; console.log(String(requiredJobs('ci').length));";
    const { status, stdout, stderr } = spawnSync(process.execPath, ['--input-type=module', '-e', program], {
      cwd,
      encoding: 'utf8',
    });
    return status === 0 ? Number(stdout) : stderr.match(/Cannot read the release gates/)?.[0];
  };
  equal(count(gates), 8);
  for (const name of names) {
    const shorter = gates.replace('  "' + name + '"\n', '');
    ok(shorter !== gates, name);
    equal(count(shorter), 'Cannot read the release gates', name);
  }
});

test('a full CI run has exactly the jobs that a release requires, in the test of the gates too', () => {
  const source = readFileSync('.github/workflows/ci.yml', 'utf8');
  const job = (name) => source.split('\n  ' + name + ':\n')[1].split(/\n  [\w-]+:\n/)[0];
  // GitHub puts the values of the matrix behind the name, in their order, and leaves out empty ones.
  const names = (name, rows) => rows.map((row) => name + ' (' + row.filter((value) => value !== '').join(', ') + ')');
  // Linux and Windows lint in separate jobs, each with the name the publication gate requires.
  const lint = ['lint-linux', 'lint-windows'].map((name) => [job(name).match(/^    name: (.+)$/m)[1]]);
  // The last list is the one for every route but the two short ones.
  const test = JSON.parse([...job('test').matchAll(/'(\[\{.*\}\])'/g)].at(-1)[1]).map((row) => Object.entries(row).filter(([key]) => key !== 'fallback_os').map(([, value]) => String(value)));
  // The browser workflows of Linux have a job of their own beside its tests.
  const browser = job('browser').match(/^    name: (.+)$/m)[1];
  const real = [job('result').match(/^    name: (.+)$/m)[1], 'preflight', ...lint.map(([name]) => name), ...names('test', test), browser];
  ok(job('preflight'));
  deepEqual(requiredJobs('ci').sort(), real.sort());

  const gates = readFileSync('scripts/test-publish.sh', 'utf8');
  const stand = JSON.parse(gates.match(/^ci_jobs='([^']+)'/m)[1]);
  equal(stand.total_count, stand.jobs.length);
  deepEqual(stand.jobs.map((j) => j.name).sort(), real);
  const dropped = gates.split('\nci_names=(')[1].split("')\n")[0] + "'";
  deepEqual([...dropped.matchAll(/'([^']+)'|(\S+)/g)].map((m) => m[1] ?? m[2]).sort(), real);
});

// Both runs take simulated minutes. The release run ends well only once CI is green, as its own gate demands.
function live(events) {
  const f = fixture();
  const queue = [];
  let now = 0;
  f.env.AUTHORIZE_PUBLICATION = 'false';
  f.run = (id) => f.runs.find((r) => r.id === id);
  f.busy = (r) => Object.assign(r, { status: 'in_progress', conclusion: null });
  f.finish = (id, conclusion) => Object.assign(f.run(id), { status: 'completed', conclusion });
  f.afterDispatch = (r) => {
    if (r.id === 3) return;
    f.busy(r);
    if (r.id === 2) {
      f.saved = f.release;
      delete f.release;
      f.started = now;
    }
  };
  function pump() {
    queue.sort((a, b) => a.at - b.at);
    const next = queue.shift();
    now = Math.max(now, next.at);
    if (now > 350 * 60000) fail('Waited longer than the controller may run');
    for (const minute of Object.keys(events).map(Number)) {
      if (minute * 60000 > now) continue;
      const event = events[minute];
      delete events[minute];
      event(f);
    }
    if (f.installed && f.run(1).conclusion === 'success' && f.run(2).status === 'in_progress') {
      f.finish(2, 'success');
      f.release = f.saved;
    }
    f.ended = now / 60000;
    next.resolve();
  }
  f.wait = (ms) =>
    new Promise((resolve) => {
      queue.push({ at: now + ms, resolve });
      setImmediate(pump);
    });
  f.paths = () => f.calls.map((c) => c.path);
  return f;
}
const dispatches = ['actions/workflows/ci.yml/dispatches', 'actions/workflows/release.yml/dispatches'];
const stopCi = 'actions/runs/1/cancel';
const stopDraft = 'actions/runs/2/cancel';
const installed = (f) => (f.installed = true);
const green = (f) => f.finish(1, 'success');
// A failed assertion on a runner that was assigned. Nothing about it is temporary.
function brokenTest(f, id, name, step) {
  f.edit = (jobs, of) => {
    if (of !== id || f.run(id).conclusion !== 'failure') return;
    for (const job of jobs) if (id === 2 && /^(?:wait-for-ci|draft)$/.test(job.name)) job.conclusion = 'skipped';
    if (id === 2) jobs[2].conclusion = 'success';
    const job = jobs.find((j) => j.name.startsWith(name));
    Object.assign(job, { conclusion: 'failure', runner_id: 7, steps: [{ name: step, conclusion: 'failure' }] });
  };
  f.finish(id, 'failure');
}
const missingMac = (f) => {
  f.edit = (jobs, id) => {
    if (id !== 1 || f.run(1).conclusion !== 'failure') return;
    Object.assign(
      jobs.find((j) => j.name.startsWith('test (macos')),
      { conclusion: 'cancelled', runner_id: 0 },
    );
    jobs.find((j) => j.name === 'CI result').conclusion = 'failure';
  };
  f.finish(1, 'failure');
};

test('CI and the installers start together and the draft appears when both have passed', async () => {
  for (const [events, minutes] of [
    [{ 24: green, 45: installed }, 45],
    [{ 20: installed, 40: green }, 40],
  ]) {
    const f = live(events);
    equal((await f.execute()).public, false);
    deepEqual(f.paths(), dispatches);
    equal(f.calls[1].inputs.ci_run, '1');
    equal(f.started, 0);
    equal(f.ended, minutes);
  }
});

test('a real CI failure stops the installers and no draft is ever written', async () => {
  const f = live({ 10: (f) => brokenTest(f, 1, 'test (ubuntu', 'Rust tests'), 20: installed });
  await rejects(f.execute(), /without a confirmed temporary cause/);
  deepEqual(f.paths(), [...dispatches, stopDraft]);
  equal(f.release, undefined);
  equal(f.checks.length, 0);
  equal(f.ended, 10);
});

// The recovery listener hears only of a run that a person started. This controller never repeats such a run,
// also not an attempt of it that the listener asked for.
test('a CI run that recovers from a missing Mac still leads to one draft from the same installers', async () => {
  const f = live({
    5: missingMac,
    8: (f) => {
      f.run(1).run_attempt++;
      f.run(1).triggering_actor = { login: 'github-actions[bot]' };
      f.busy(f.run(1));
    },
    20: installed,
    33: green,
  });
  const ci = f.busy(f.add(1));
  ci.actor = ci.triggering_actor = { login: 'golam-sorwar' };
  equal((await f.execute()).public, false);
  deepEqual(f.paths(), [dispatches[1]]);
  equal(f.ended, 33);
});

const macJob = 'actions/jobs/' + (10 + requiredJobs('ci').indexOf('test (macos-15, false, macos-apple-silicon)')) + '/rerun';

test('a CI run that the controller started is repeated by the controller, because no listener hears of it', async () => {
  // The run keeps its actor when the owner repeats it by hand, and the listener still hears nothing.
  for (const again of ['github-actions[bot]', 'golam-sorwar']) {
    const f = live({
      5: (f) => {
        f.run(1).triggering_actor = { login: again };
        missingMac(f);
      },
      20: installed,
      33: green,
    });
    f.rerunOf = () => f.run(1);
    f.afterRerun = (run) => {
      delete f.edit;
      f.busy(run);
    };
    equal((await f.execute()).public, false);
    deepEqual(f.paths(), [...dispatches, macJob]);
    equal(f.run(1).run_attempt, 2);
    equal(f.ended, 33);
    ok(f.reported.includes('- Recovery started for job ' + macJob.split('/')[2] + ' on attempt 2'));
    equal(f.failures.size, 0);
  }
});

test('several jobs of its own CI run that found no machine are repeated with one request', async () => {
  const f = live({
    5: (f) => {
      f.edit = (jobs, id) => {
        if (id !== 1 || f.run(1).conclusion !== 'failure') return;
        for (const job of jobs.filter((j) => /^(?:lint|test) \(/.test(j.name))) Object.assign(job, { conclusion: 'cancelled', runner_id: 0 });
        const gate = jobs.find((j) => j.name === 'CI result');
        Object.assign(gate, { conclusion: 'failure', steps: [{ name: 'Require every selected check to succeed', conclusion: 'failure' }] });
      };
      f.finish(1, 'failure');
    },
    20: installed,
    33: green,
  });
  f.afterRerun = (run) => {
    delete f.edit;
    f.busy(run);
  };
  equal((await f.execute()).public, false);
  deepEqual(f.paths(), [...dispatches, 'actions/runs/1/rerun-failed-jobs']);
});

test('the controller repeats its own CI run only on unchanged evidence, while it may write, and twice at most', async () => {
  for (const [change, problem] of [
    [(f) => f.finish(1, 'cancelled'), /Recovery eligibility changed/],
    [(f) => (f.run(1).actor = { login: 'golam-sorwar' }), /Recovery eligibility changed/],
    [(f) => f.run(1).run_attempt++, /Recovery eligibility changed/],
    [(f) => brokenTest(f, 1, 'test (ubuntu', 'Rust tests'), /without a confirmed temporary cause/],
    [(f) => f.runs.unshift({ ...f.run(1), id: 7 }), /A newer ci run exists/],
    [(f) => (f.sha = 'e'.repeat(40)), /Main moved/],
    [(f) => (f.controller = { status: 'completed' }), /no longer active/],
    [(f) => (f.targetState = 'disabled_manually'), /ci.yml is enabled/],
    [(f) => (f.controllerState = 'disabled_manually'), /prepare-release.yml is enabled/],
  ]) {
    const f = live({ 5: missingMac });
    const wait = f.wait;
    // The first pause after the failure is the one before the repetition.
    f.wait = (ms) => {
      if (f.run(1)?.conclusion === 'failure' && !f.changed) f.changed = change(f) ?? true;
      return wait(ms);
    };
    await rejects(f.execute(), problem);
    ok(!f.paths().some((path) => path.includes('rerun')), String(problem));
  }

  // A third attempt that fails is final, as it is for the listener.
  const f = live({ 5: missingMac });
  f.rerunOf = () => f.run(1);
  f.afterRerun = (run) => (run.conclusion = 'failure');
  await rejects(f.execute(), /without a confirmed temporary cause/);
  deepEqual(f.paths(), [...dispatches, macJob, macJob, stopDraft]);
  equal(f.run(1).run_attempt, 3);
  deepEqual([...f.failures.values()].map((failure) => [failure.mode, failure.run, failure.attempt, failure.job.name]), [
    ['ci', 1, 3, 'test (macos-15, false, macos-apple-silicon)'],
  ]);
});

test('a missing Mac for an installer is recovered while CI is still running', async () => {
  const f = live({
    10: (f) => f.finish(2, 'failure'),
    30: installed,
    50: green,
  });
  f.afterRerun = (run) => {
    f.busy(run);
    delete f.release;
  };
  equal((await f.execute()).public, false);
  deepEqual(f.paths(), [...dispatches, 'actions/jobs/12/rerun']);
  equal(f.ended, 50);
});

test('after a real installer failure CI goes on and a second controller uses the same run', async () => {
  for (const [events, minutes] of [
    [{ 40: installed, 50: green }, 50],
    [{ 24: green, 60: installed }, 60],
  ]) {
    const f = live({ 15: (f) => brokenTest(f, 2, 'build-windows', 'Sign the Tauri updater package'), ...events });
    await rejects(f.execute(), /without a confirmed temporary cause/);
    equal(f.ended, 15);
    deepEqual(f.paths(), dispatches);
    equal(f.run(1).status, 'in_progress');

    // The owner starts the release of the same commit again. The first attempt stays in the history.
    f.run(2).id = 5;
    delete f.edit;
    f.env.GITHUB_RUN_ID = '100';
    equal((await f.execute()).public, false);
    deepEqual(f.paths(), [...dispatches, dispatches[1]]);
    deepEqual([f.calls[2].inputs.controller, f.calls[2].inputs.ci_run], ['100', '1']);
    equal(f.started, 15 * 60000);
    equal(f.ended, minutes);
  }
});

test('when main moves the controller stops both runs without waiting for them to end', async () => {
  const moves = { 10: (f) => (f.sha = 'e'.repeat(40)) };
  const f = live({ ...moves });
  await rejects(f.execute(), /Main moved/);
  deepEqual(f.paths().sort(), [...dispatches, stopCi, stopDraft].sort());
  equal(f.ended, 10);

  // An earlier controller started this CI run. One that the owner started by hand is never stopped.
  for (const byOwner of [false, true]) {
    const f = live({ ...moves });
    const ci = f.busy(f.add(1));
    if (byOwner) ci.actor = ci.triggering_actor = { login: 'golam-sorwar' };
    await rejects(f.execute(), /Main moved/);
    deepEqual(f.paths().sort(), [dispatches[1], ...(byOwner ? [] : [stopCi]), stopDraft].sort());
    equal(f.run(1).conclusion, byOwner ? null : 'cancelled');
  }
});

test('a release run is left alone once CI is green because it may be writing the draft', async () => {
  const f = live({ 10: green, 20: (f) => (f.sha = 'e'.repeat(40)) });
  await rejects(f.execute(), /Main moved/);
  deepEqual(f.paths(), dispatches);
});

test('an unreadable answer from GitHub ends the controller but cancels nothing', async () => {
  const once = (f) => {
    f.observe = () => {
      delete f.observe;
      throw new Error('HTTP 502');
    };
  };
  const f = live({ 10: once });
  await rejects(f.execute(), /HTTP 502/);
  deepEqual(f.paths(), dispatches);
});

test('a run that cannot be stopped does not hide why the release stopped', async () => {
  const f = live({ 10: (f) => brokenTest(f, 1, 'preflight', 'Rust tests') });
  f.refuseCancel = true;
  await rejects(f.execute(), /without a confirmed temporary cause/);
  deepEqual(f.paths(), [...dispatches, stopDraft]);
});

test('a later CI run cannot take the place of the one this controller chose', async () => {
  const f = live({
    10: (f) => {
      const other = { ...f.run(1), id: 7, status: 'completed', conclusion: 'success' };
      f.runs.unshift(other);
    },
    20: installed,
    30: green,
  });
  f.env.AUTHORIZE_PUBLICATION = 'true';
  await rejects(f.execute(), /Production evidence changed/);
  deepEqual(f.paths(), dispatches);
});

test('a missing required CI job stops the release even when CI calls itself green', async () => {
  for (const name of [...requiredJobs('ci'), 'scope', 'website / verify']) {
    const f = live({ 20: installed, 30: green });
    f.edit = (jobs, id) => {
      if (id === 1)
        jobs.splice(
          jobs.findIndex((j) => j.name === name),
          1,
        );
    };
    await rejects(f.execute(), /Missing mandatory production job/);
    deepEqual(f.paths(), dispatches);
  }
});

// A manual CI run can keep results of earlier runs. Its title then ends with these words. See ci-reuse.mjs.
const keptTitle = 'Production CI at ' + sha + ' with reused results';

test('a CI run that kept earlier results, or whose title is not the one of a full run, never validates a release', async () => {
  const other = 'Production CI at ' + sha.replace(/.$/, (last) => (last === '0' ? '1' : '0'));
  for (const title of [
    keptTitle,
    'ci',
    '',
    null,
    undefined,
    other,
    'Production CI at ' + sha + ' ',
    'production ci at ' + sha,
    'PR #7 against ' + sha,
  ]) {
    // Every required job of the run passed. Only its title differs.
    const f = live({ 20: installed, 30: (f) => Object.assign(green(f), { display_title: title }) });
    await rejects(
      f.execute(),
      /This CI run kept earlier results or has an unknown title\. A release needs a full CI run/,
      String(title),
    );
    // No draft and no promotion follow, and CI is not started a second time.
    deepEqual(f.paths(), dispatches);
    equal(f.checks.length, 0);
  }
  // The same run with the title of a full run is accepted.
  const f = live({ 20: installed, 30: (f) => Object.assign(green(f), { display_title: 'Production CI at ' + sha }) });
  equal((await f.execute()).public, false);
});

test('the release stops before any build when the newest CI run of its commit kept earlier results', async () => {
  for (const state of [
    { status: 'completed', conclusion: 'success' },
    { status: 'completed', conclusion: 'failure' },
    { status: 'in_progress', conclusion: null },
    { status: 'queued', conclusion: null },
  ]) {
    const f = fixture();
    Object.assign(f.add(1), state, { display_title: keptTitle });
    // The answer comes at once. The controller does not wait for such a run to end.
    f.wait = () => fail('The release waited for a CI run with kept results');
    await rejects(f.execute(), /The newest CI run of this commit kept earlier results\. A release needs a full CI run/);
    // Nothing was started, stopped or repeated.
    deepEqual(f.calls, []);
    equal(f.checks.length, 0);
  }
  // An earlier full run that passed does not help while a run with kept results is the newest one.
  const behind = fixture();
  behind.add(1);
  behind.runs.unshift({ ...behind.runs[0], id: 7, display_title: keptTitle });
  await rejects(behind.execute(), /The newest CI run of this commit kept earlier results/);
  deepEqual(behind.calls, []);
  // After the owner has run the full CI again, the release uses that run and the older one no longer matters.
  const again = fixture();
  again.runs.push({ ...again.add(1), id: 7, display_title: keptTitle });
  equal((await again.execute()).public, true);
  equal(again.calls[0].inputs.ci_run, '1');
  ok(again.calls.every((call) => !call.path.includes('ci.yml')));
});

const release = readFileSync('.github/workflows/release.yml', 'utf8');
const section = (name) => release.split('\n  ' + name + ':\n')[1].split(/\n  (?:#|[a-z][\w-]*:\n)/)[0];

test('only one release controller runs at a time', () => {
  const workflow = readFileSync('.github/workflows/prepare-release.yml', 'utf8');
  match(workflow, /group: prepare-release-\$\{\{ github\.repository \}\}-\$\{\{ github\.ref \}\}/);
  ok(!/prepare-release-\$\{\{ github\.repository \}\}-\$\{\{ github\.ref \}\}-\$\{\{ github\.actor \}\}/.test(workflow));
  match(workflow, /cancel-in-progress: false/);
});

test('waiting for CI holds no write access and does not block another release', () => {
  const gate = section('wait-for-ci');
  match(gate, /needs: \[media, build, build-intel, build-windows, try-linux, try-windows\]/);
  match(gate, /if: \$\{\{ inputs.draft && !inputs.publish \}\}/);
  match(gate, /scripts\/publish.sh --wait-ci/);
  match(gate, /permissions:\n      contents: read\n      actions: read\n    steps:/);
  ok(!/write|concurrency|secrets\./.test(gate));
  match(section('draft'), /needs: \[media, build, build-intel, build-windows, try-linux, try-windows, wait-for-ci\]/);
  const minutes = Number(gate.match(/timeout-minutes: (\d+)/)[1]);
  const script = Number(readFileSync('scripts/publish.sh', 'utf8').match(/date \+%s\) \+ (\d+) \* 3600/)[1]) * 60;
  const controller = Number(readFileSync('.github/workflows/prepare-release.yml', 'utf8').match(/timeout-minutes: (\d+)/)[1]);
  ok(script < minutes && minutes < controller);
});

test('a release build on main keeps its Rust libraries when a later step fails, but never an unfinished build', () => {
  const steps = section('build')
    .split('\n    steps: &steps\n')[1]
    .split(/\n(?=      - )/);
  const at = (text) => steps.findIndex((step) => step.includes(text));
  const cache = steps[at('uses: Swatinem/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0 ')];
  match(cache, /save-if: \$\{\{ github.ref == 'refs\/heads\/main' \}\}/);
  // Set there, it would also store a build that broke off, and an entry with the same key is never replaced.
  ok(!cache.includes('cache-on-failure'));
  const keep = at('CACHE_ON_FAILURE');
  equal(keep, at('name: Build the installer') + 1);
  match(steps[keep], /\n        if: github.ref == 'refs\/heads\/main'\n/);
  match(steps[keep], /run: echo "CACHE_ON_FAILURE=true" >> "\$GITHUB_ENV"/);
  equal(release.split('CACHE_ON_FAILURE').length, 2);
});

test('an interrupted trial of an installer is repeated for a draft, whatever files the builds have left', async () => {
  const f = fixture();
  f.add(1);
  for (const name of ['installer-linux-x64', 'installer-windows-x64', 'tools-windows-x64', 'media-windows-x64'])
    f.artifacts.push({ name, expired: false, size_in_bytes: 10 });
  f.afterDispatch = (run) => {
    if (run.id !== 2) return;
    run.conclusion = 'failure';
    f.saved = f.release;
    delete f.release;
  };
  let id;
  f.edit = (jobs, of) => {
    if (of !== 2 || jobs[2].conclusion !== 'cancelled') return;
    jobs[2].conclusion = 'success';
    const target = jobs.find((job) => job.name.startsWith('try-windows'));
    id = target.id;
    Object.assign(target, { conclusion: 'cancelled', runner_id: 0 });
  };
  equal((await f.execute()).public, true);
  equal(f.calls[1].path, 'actions/jobs/' + id + '/rerun');
});

test('a build that left its test tools cannot be repeated for a draft', async () => {
  const f = fixture();
  f.add(1);
  f.artifacts.push({ name: 'tools-linux-x64', expired: false, size_in_bytes: 10 });
  f.afterDispatch = (run) => {
    run.conclusion = 'failure';
    delete f.release;
  };
  await rejects(f.execute(), /colliding artifact/);
  equal(f.calls.length, 1);
});

const stepScript = (job, name) =>
  section(job)
    .split('      - name: ' + name + '\n')[1]
    .split('        run: |\n')[1]
    .split(/\n(?! {10}|$)/)[0]
    .replaceAll(/^ {10}/gm, '');

test('old Rust caches are deleted after each group of builds, only on main and never by a job that builds', () => {
  const jobs = Object.fromEntries(
    release
      .split('\njobs:\n')[1]
      .split(/\n(?=  [\w-]+:\n)/)
      .map((text) => [text.match(/^\s*([\w-]+):/)[1], text]),
  );
  const cleaning = Object.keys(jobs).filter((name) => /\bactions: write\b/.test(jobs[name]));
  deepEqual(cleaning, ['caches-build', 'caches-windows', 'caches-intel']);
  for (const [name, needs, entries] of [
    ['caches-build', 'build', 'linux-x64-build macos-apple-silicon-build'],
    ['caches-windows', 'build-windows', 'windows-x64-build'],
    ['caches-intel', 'build-intel', 'macos-intel-build'],
  ]) {
    ok(jobs[name].includes('\n    needs: ' + needs + '\n'), name);
    match(jobs[name], /\n    if: github.ref == 'refs\/heads\/main' && !inputs.publish && !cancelled\(\)/);
    match(jobs[name], /\n    permissions:\n      contents: read\n      actions: write\n    steps:/);
    ok((jobs[name] + '\n').includes('run: node .github/ci-caches.mjs ' + entries + '\n'), name);
  }
});

test('the log of a failed engine build is kept and never counts as an installer', () => {
  const steps = (name) => section(name).split(/\n(?=      - )/);
  const after = (list, text) => list[list.findIndex((step) => step.includes(text)) + 1];
  for (const [list, build, name] of [
    [steps('media'), 'node scripts/ffmpeg.mjs windows-x64', 'media-windows-x64'],
    [steps('build'), 'name: Prepare PDF, OCR and model files', '${{ matrix.name }}'],
  ]) {
    const keep = after(list, build);
    match(keep, /\n        if: failure\(\)\n/);
    ok(keep.includes('name: engine-log-' + name + '-attempt-${{ github.run_attempt }}\n'), name);
    match(keep, /path: vendor\/logs\/\n          if-no-files-found: ignore/);
  }
});

test('every list of release jobs is the one of release.yml, and no draft exists without a single one of them', async () => {
  const needs = (job) =>
    section(job)
      .match(/\n    needs: \[(.+)\]\n/)[1]
      .split(', ');
  const real = ['plan', ...needs('draft'), 'draft'].flatMap((job) => {
    const legs = [...section(job).matchAll(/\n          - \{ os: (\S+), fallback_os: (\S+), name: (\S+) \}/g)];
    return legs.length ? legs.map(([, os, , name]) => job + ' (' + os + ', ' + name + ')') : [job];
  });
  equal(real.filter((name) => name.startsWith('try-')).length, 2);
  // GitHub starts a job only when all it needs has passed, unless its condition asks for the state itself.
  deepEqual([...needs('wait-for-ci'), 'wait-for-ci'], needs('draft'));
  for (const job of ['wait-for-ci', 'draft']) match(section(job), /if: \$\{\{ inputs.draft && !inputs.publish \}\}\n/);

  // publish.sh, which the controller reads too.
  deepEqual(requiredJobs('draft').sort(), [...real].sort());

  // verify-release.mjs
  const steps = [...release.matchAll(/^      (?:- |  )name: (.+)$/gm)].map((m) => ({ name: m[1], conclusion: 'success' }));
  const jobs = real.map((name) => ({ name, conclusion: 'success', run_attempt: 1, steps }));
  checkJobs(jobs, 1);

  for (const name of real) {
    const others = jobs.filter((job) => job.name !== name);
    throws(() => checkJobs(others, 1), /Missing or duplicate/);
    for (const conclusion of ['failure', 'skipped', 'cancelled']) {
      throws(
        () => checkJobs([...others, { ...jobs[0], name, conclusion }], 1),
        (error) => error.actual === conclusion && error.expected === 'success' && error.message.startsWith(name),
      );
      const f = fixture();
      f.edit = (list, id) => id === 2 && (list.find((job) => job.name === name).conclusion = conclusion);
      await rejects(f.execute(), /Missing mandatory draft job/, name);
    }
    const f = fixture();
    f.edit = (list, id) =>
      id === 2 &&
      list.splice(
        list.findIndex((job) => job.name === name),
        1,
      );
    await rejects(f.execute(), /Missing mandatory draft job/, name);

    // ci-recover.mjs knows each job that a missing machine can stop.
    if (name === 'plan') continue;
    const again = live({ 10: (f) => f.finish(2, 'failure'), 30: installed, 50: green });
    let lost;
    again.edit = (list, id) => {
      if (id !== 2 || again.run(2).conclusion !== 'failure') return;
      list[2].conclusion = 'success';
      const job = list.find((job) => job.name === name);
      Object.assign(job, { conclusion: 'cancelled', runner_id: 0 });
      lost = job.id;
    };
    again.afterRerun = (run) => {
      again.busy(run);
      delete again.release;
    };
    await again.execute();
    deepEqual(again.paths(), [...dispatches, 'actions/jobs/' + lost + '/rerun'], name);
  }
});

test('a trial on main stores every engine and library under the key and paths that a draft reads', () => {
  const builds = ['build', 'build-intel', 'build-windows'];
  const machines = builds.flatMap((job) =>
    [...section(job).matchAll(/\n          - \{ os: (\S+), fallback_os: (\S+), name: (\S+) \}/g)].map(([, os, , name]) => ({ job, os, name })),
  );
  deepEqual(machines.map((m) => m.name).sort(), ['linux-x64', 'macos-apple-silicon', 'macos-intel', 'windows-x64']);
  for (const job of builds.slice(1)) match(section(job), /\n    steps: \*steps/);

  // What was chosen at the start decides which jobs run, but nothing inside a job that builds.
  for (const job of ['media', ...builds]) {
    const [head, steps] = section(job).split('\n    steps:');
    ok(!/inputs\./.test(steps), job);
    ok(!/\n    env:/.test(head), job);
    match(head, /(?:^|\n)    if: \$\{\{ !inputs.publish(?: && \(inputs.intel \|\| inputs.draft\))? \}\}/);
  }
  // The Rust action puts the values of such variables into its key.
  const env = release.split('\nenv:\n')[1].split('\njobs:')[0];
  const chosen = [...env.matchAll(/^  (\w+): \$\{\{/gm)].map((m) => m[1]);
  equal(chosen.length, 5);
  for (const name of chosen) ok(!/^(?:CARGO|CC|CFLAGS|CXX|CMAKE|RUST)/.test(name), name);

  const anchors = {};
  const value = (step, name) => {
    const text = step.match(new RegExp('\\n {10}' + name + ': (.*(?:\\n {12}.*)*)'))?.[1];
    const [, sign, anchor, rest] = text?.match(/^([&*])([\w-]+) ?([\s\S]*)$/) ?? [];
    if (sign === '&') anchors[anchor] = rest;
    return sign ? anchors[anchor] : text;
  };
  const caches = ['media', 'build'].flatMap((job) =>
    section(job)
      .split(/\n(?=      - )/)
      .filter((step) => step.includes('uses: actions/cache'))
      .map((step) => ({
        use: step.match(/uses: actions\/(\S+)@/)[1],
        id: step.match(/\n        id: (\S+)/)?.[1],
        when: step.match(/\n        if: (.*)/)?.[1],
        path: value(step, 'path'),
        key: value(step, 'key'),
        across: value(step, 'enableCrossOsArchive'),
      })),
  );
  const reads = caches.filter((c) => c.use === 'cache/restore');
  const writes = caches.filter((c) => c.use === 'cache/save');
  equal(reads.length, 3);
  equal(writes.length, 3);
  for (const save of writes) {
    const from = save.key.match(/^\$\{\{ steps\.(\w+)\.outputs\.cache-primary-key \}\}$/)?.[1];
    const read = reads.find((c) => (from ? c.id === from : c.key === save.key));
    ok(read, save.key);
    deepEqual([save.path, save.across], [read.path, read.across]);
    // It is stored when it was not found, on every kind of run.
    ok(save.when.endsWith('steps.' + read.id + ".outputs.cache-hit != 'true'"), save.when);
    ok(!/inputs|event/.test(save.when), save.when);
  }
  // These two are read and stored by one step: the engine for Windows and the tools of a Mac.
  deepEqual(
    caches.filter((c) => c.use === 'cache').map((c) => c.key.split('-$')[0]),
    ['media-windows-x64', 'mac-tools'],
  );
  // No two systems share an entry, except for the files that are the same everywhere.
  match(reads.find((c) => c.id === 'media').key, /^media-\$\{\{ matrix\.name \}\}-/);
  match(reads.find((c) => c.id === 'ocr').key, /^ocr-\$\{\{ matrix\.os \}\}-/);
  deepEqual(
    reads.filter((c) => c.across).map((c) => c.id),
    ['data'],
  );

  // The names of the Rust entries come from the job and the matrix. Each one is cleaned after its own build.
  const rust = section('build').split('uses: Swatinem/rust-cache@')[1].split('\n      - ')[0];
  match(rust, /\n          save-if: \$\{\{ github.ref == 'refs\/heads\/main' \}\}/);
  match(
    rust,
    /\n          shared-key: \$\{\{ matrix.name \}\}-build-\$\{\{ env.ImageOS \|\| matrix.os \}\}/,
  );
  const cleaned = { build: 'caches-build', 'build-intel': 'caches-intel', 'build-windows': 'caches-windows' };
  for (const { job, name } of machines) {
    const entry = name === 'macos-intel' ? 'macos-intel-build' : name + '-' + job;
    const names = section(cleaned[job]).split('ci-caches.mjs ')[1].split('\n')[0].split(' ');
    equal(names.filter((n) => (entry + '-').startsWith(n + '-')).length, 1, entry);
    ok(!/inputs\.draft/.test(section(cleaned[job])), 'A trial cleans as well');
  }
});

test('Linux and Windows installers are tried in a job of their own on exactly the files that were built', (t) => {
  for (const [job, build] of [
    ['try-linux', 'build'],
    ['try-windows', 'build-windows'],
  ]) {
    match(section(job), new RegExp('\\n    needs: ' + build + '\\n'));
    ok(section(build).includes('_x64: ${{ steps.sums.outputs.sums }}'));
    const platform = job.slice('try-'.length);
    ok(section(job).includes('SUMS: ${{ needs.' + build + '.outputs.' + platform + '_x64 }}'));
    ok(!/pnpm|cargo|rustup|secrets\\.|package\\.mjs/.test(section(job)), job);
  }
  // Without this condition a Mac that failed or was never assigned would prevent the trial on Linux.
  match(section('try-linux'), /if: \$\{\{ !cancelled\(\) && !inputs.publish && needs.build.outputs.linux_x64 != '' \}\}/);
  const record = stepScript('build', 'Record the checksums of the installers for their trial');
  const check = stepScript('try-linux', 'Check the downloaded files against the checksums of the build');
  const cwd = mkdtempSync(join(tmpdir(), 'try & check '));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const bash = (script, env) =>
    spawnSync('bash', ['--noprofile', '--norc', '-eo', 'pipefail', '-c', script], {
      cwd,
      encoding: 'utf8',
      env: { ...process.env, ...env },
    });
  const fresh = () => {
    rmSync(join(cwd, 'installers'), { recursive: true, force: true });
    mkdirSync(join(cwd, 'installers'));
    for (const name of ['QuireHut-linux-x64.deb', 'QuireHut-linux-x64.AppImage', 'QuireHut-linux-x64-setup.tar.gz'])
      writeFileSync(join(cwd, 'installers', name), 'bytes of ' + name);
  };
  fresh();
  const recorded = bash(record, { GITHUB_OUTPUT: join(cwd, 'output') });
  equal(recorded.status, 0, recorded.stderr);
  const sums = readFileSync(join(cwd, 'output'), 'utf8').match(/^sums<<(\S+)\n([\s\S]*)\n\1\n$/)[2];
  equal(sums.split('\n').length, 3);
  const verdict = (text = sums) => bash(check, { SUMS: text }).status === 0;
  equal(verdict(), true);
  // Git for Windows marks the files as binary.
  equal(verdict(sums.replaceAll('  ', ' *')), true);
  equal(verdict(''), false);
  equal(verdict(sums + '\nno checksum'), false);
  writeFileSync(join(cwd, 'installers/QuireHut-linux-x64.deb'), 'other bytes');
  equal(verdict(), false);
  fresh();
  writeFileSync(join(cwd, 'installers/extra.exe'), 'not recorded');
  equal(verdict(), false);
  fresh();
  rmSync(join(cwd, 'installers/QuireHut-linux-x64.deb'));
  equal(verdict(), false);
});

test('the step that writes a draft looks at CI immediately before and writes nothing when it is not green', (t) => {
  const step = section('draft').split('- name: Make the draft after checking main again\n')[1];
  const script = step
    .split('run: |\n')[1]
    .split('\n        env:')[0]
    .replaceAll(/^ {10}/gm, '');
  const cwd = mkdtempSync(join(tmpdir(), 'draft-'));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  for (const dir of ['bin', 'scripts', '.github', 'apps/desktop', 'all']) mkdirSync(join(cwd, dir), { recursive: true });
  writeFileSync(join(cwd, 'apps/desktop/package.json'), '{"version":"1.2.3"}');
  writeFileSync(join(cwd, 'all/SHA256SUMS.txt'), 'sums');
  writeFileSync(
    join(cwd, '.github/release-authority.mjs'),
    "import { appendFileSync } from 'node:fs'; appendFileSync('log', 'authority\\n'); if (process.env.BAD === 'authority') process.exit(1);",
  );
  writeFileSync(
    join(cwd, '.github/automation.mjs'),
    "import { appendFileSync } from 'node:fs'; appendFileSync('log', 'guard\\n'); if (process.env.BAD === 'guard') process.exit(1);",
  );
  const record = (name) => '#!/usr/bin/env bash\necho "' + name + ' $*" >> log\n';
  writeFileSync(join(cwd, 'scripts/publish.sh'), record('check') + '[[ "$1" != "$BAD" ]]\n', { mode: 0o755 });
  writeFileSync(join(cwd, 'bin/gh'), record('gh') + 'if [[ "$2" == view ]]; then echo 5; fi\n', { mode: 0o755 });
  const steps = (controller, bad) => {
    writeFileSync(join(cwd, 'log'), '');
    const { status, stderr } = spawnSync('bash', ['-c', script], {
      cwd,
      encoding: 'utf8',
      env: {
        ...process.env,
        PATH: join(cwd, 'bin') + delimiter + process.env.PATH,
        CONTROLLER: controller,
        BAD: bad,
        GITHUB_SHA: sha,
        GITHUB_RUN_ID: '2',
        GITHUB_RUN_ATTEMPT: '1',
        GITHUB_STEP_SUMMARY: join(cwd, 'summary'),
      },
    });
    const log = readFileSync(join(cwd, 'log'), 'utf8').trim().split('\n');
    return { status, stderr, log: log.map((line) => line.split(' ').slice(0, 3).join(' ')) };
  };
  const good = steps('99', '');
  equal(good.status, 0, good.stderr);
  deepEqual(good.log.slice(-3), ['check --check-ci', 'gh release create', 'gh release view']);
  equal(good.log.at(-4), 'guard');
  const disabled = steps('', 'guard');
  ok(disabled.status !== 0 && !disabled.log.includes('gh release create'));
  for (const bad of ['authority', '--check-draft', '--check-ci', 'guard']) {
    const { status, log } = steps('99', bad);
    ok(status !== 0, bad);
    ok(!log.includes('gh release create'), bad);
  }
  // A draft started by hand is written as before. Publication checks its CI run.
  const manual = steps('', '--check-ci');
  equal(manual.status, 0, manual.stderr);
  ok(!manual.log.includes('check --check-ci'));
});

test('a downloaded installer runs again although the upload took its permission, and keeps its bytes', (t) => {
  const top = mkdtempSync(join(tmpdir(), 'permission & run '));
  t.after(() => rmSync(top, { recursive: true, force: true }));
  const names = ['QuireHut-linux-x64.deb', 'QuireHut-linux-x64.AppImage', 'QuireHut-linux-x64-setup.tar.gz'];
  const bash = (cwd, script, env = {}) =>
    spawnSync('bash', ['--noprofile', '--norc', '-eo', 'pipefail', '-c', script], {
      cwd,
      encoding: 'utf8',
      env: { ...process.env, ...env },
    });
  const good = (r) => equal(r.status, 0, r.stderr) ?? r.stdout;
  const mode = (file) => statSync(file).mode & 0o777;
  const program = (file, says) => {
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, '#!/bin/sh\necho ' + says + '\n', { mode: 0o755 });
  };

  // The machine that builds. The archives hold programs too.
  const built = join(top, 'built');
  program(join(built, 'installers', names[1]), 'AppImage');
  program(join(built, 'QuireHut-Setup/QuireHut.AppImage'), 'archived');
  program(join(built, 'target/release/ff-harness'), 'harness');
  mkdirSync(join(built, 'apps/desktop/dist'), { recursive: true });
  writeFileSync(join(built, 'apps/desktop/dist/index.html'), 'page');
  writeFileSync(join(built, 'installers', names[0]), 'package');
  good(bash(built, 'tar -czf installers/' + names[2] + ' QuireHut-Setup'));
  const pack = stepScript('build', 'Pack the tools of the trial').replace(/\$\{\{ runner\.os == 'Windows'.*?\}\}/, '');
  good(bash(built, pack));
  good(
    bash(built, stepScript('build', 'Record the checksums of the installers for their trial'), {
      GITHUB_OUTPUT: join(top, 'output'),
    }),
  );
  const sums = readFileSync(join(top, 'output'), 'utf8').match(/^sums<<(\S+)\n([\s\S]*)\n\1\n$/)[2];

  // An artifact keeps names and bytes, but no permissions.
  const download = () => {
    const tried = mkdtempSync(join(top, 'tried '));
    for (const dir of ['installers', 'tools']) {
      mkdirSync(join(tried, dir));
      for (const name of readdirSync(join(built, dir))) {
        const file = join(tried, dir, name);
        writeFileSync(file, readFileSync(join(built, dir, name)));
        // Simulate the runner's artifact permissions even under a private local umask.
        chmodSync(file, 0o644);
      }
    }
    good(bash(tried, stepScript('try-linux', 'Check the downloaded files against the checksums of the build'), { SUMS: sums }));
    return tried;
  };
  const tried = download();
  const image = join(tried, 'installers', names[1]);
  equal(spawnSync(image).error?.code, 'EACCES');

  const allow = stepScript('try-linux', 'Allow the downloaded AppImage to run');
  ok(!/chmod[^\n]*(?:-R|\*)/.test(allow));
  good(bash(tried, 'umask 022\n' + allow));
  equal(good(spawnSync(image, { encoding: 'utf8' })), 'AppImage\n');
  for (const name of names) {
    const file = join(tried, 'installers', name);
    deepEqual(readFileSync(file), readFileSync(join(built, 'installers', name)), name);
    equal(mode(file), name === names[1] ? 0o755 : 0o644, name);
  }

  // The programs inside the two archives never lost their permission.
  const [unpack] = stepScript('try-linux', 'Test the Linux setup wizard').split('\n');
  match(unpack, /^tar /);
  good(bash(tried, unpack, { RUNNER_TEMP: tried }));
  equal(good(spawnSync(join(tried, 'QuireHut-Setup/QuireHut.AppImage'), { encoding: 'utf8' })), 'archived\n');
  good(bash(tried, section('try-linux').match(/- run: (tar -xzf tools\/.*)/)[1]));
  equal(good(spawnSync(join(tried, 'target/release/ff-harness'), { encoding: 'utf8' })), 'harness\n');
  equal(readFileSync(join(tried, 'apps/desktop/dist/index.html'), 'utf8'), 'page');

  // A change of the content while the permission is set stops the trial, and so does a missing file.
  const other = download();
  program(join(top, 'bin/chmod'), 'changed >> "$2"');
  notEqual(bash(other, allow, { PATH: join(top, 'bin') + ':' + process.env.PATH }).status, 0);
  rmSync(join(other, 'installers', names[1]));
  notEqual(bash(other, allow).status, 0);

  // Nothing goes back from the trial to the files that are released.
  deepEqual(
    [...section('try-linux').matchAll(/uses: actions\/upload-artifact[\s\S]*?\n          name: (\S+)/g)].map((m) => m[1]),
    [],
  );
  match(section('build'), /- &tried\n        uses: actions\/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7\.0\.2[\s\S]*?\n          name: tried-/);
});

// Each reply is a text, or the error that the command gives. Time passes only in pauses and in a hanging request.
function client(...replies) {
  const calls = [];
  const pauses = [];
  let now = 0;
  const api = github({
    now: () => now,
    pause: (ms) => {
      pauses.push(ms);
      now += ms;
    },
    run: (_, args, { timeout }) => {
      calls.push({ args, timeout });
      const reply = replies.shift();
      ok(reply, 'An unexpected request');
      if (typeof reply === 'string') return reply;
      if (reply.code === 'ETIMEDOUT') now += timeout;
      throw Object.assign(new Error('Command failed'), reply);
    },
  });
  return { ...api, calls, pauses, elapsed: () => now };
}
const http = (status) => ({ status: 1, stderr: 'gh: Reply of the server (HTTP ' + status + ')\n' });
const broken = { status: 1, stderr: 'read tcp 10.1.0.4:443: read: connection reset by peer\n' };
const hanging = { code: 'ETIMEDOUT', stderr: '' };

test('two interrupted reads are followed by a third one that counts', async () => {
  for (const errors of [
    [http(502), broken],
    [http(429), http(500)],
    [http(503), http(504)],
    [hanging, { status: 1, stderr: 'error connecting to api.github.com\n' }],
    [
      { status: 1, stderr: 'Get "https://api.github.com/x": dial tcp: i/o timeout\n' },
      { status: 1, stderr: 'Get "https://api.github.com/x": unexpected EOF\n' },
    ],
  ]) {
    const c = client(...errors, '{"sha":"a"}');
    deepEqual(await c.get('commits/main'), { sha: 'a' });
    equal(c.calls.length, 3);
    deepEqual(c.pauses, [2000, 4000]);
    ok(c.calls.every(({ args }) => args.at(-1).endsWith('/commits/main') && !args.includes('--method')));
  }
});

test('a third interrupted read ends the controller', async () => {
  for (const error of [http(502), broken, hanging]) {
    const c = client(error, error, error);
    await rejects(async () => c.get('commits/main'), /Command failed/);
    equal(c.calls.length, 3);
    ok(c.elapsed() <= 60000, 'All tries together stay within the limit of one read');
  }
});

test('a refusal, a missing object and a wrong answer are never asked for again', async () => {
  for (const reply of [
    http(401),
    http(403),
    http(404),
    http(422),
    http(501),
    { status: 1, stderr: 'gh: connection reset by peer is the name of nothing (HTTP 404)\n' },
    { status: 1, stderr: 'tls: failed to verify certificate: x509: certificate has expired\n' },
    { status: 4, stderr: 'To use GitHub CLI in a GitHub Actions workflow, set the GH_TOKEN environment variable.\n' },
    { code: 'ENOBUFS', stderr: '' },
    '{"sha":',
    '<html>',
  ]) {
    const c = client(reply);
    await rejects(async () => c.get('commits/main'));
    equal(c.calls.length, 1);
    deepEqual(c.pauses, []);
  }
});

test('a write that fails once is never sent again', async () => {
  for (const path of ['actions/workflows/release.yml/dispatches', 'actions/runs/2/cancel']) {
    for (const error of [http(502), http(429), broken, hanging]) {
      const c = client(error);
      await rejects(async () => c.post(path, {}), /Command failed/);
      equal(c.calls.length, 1);
      ok(c.calls[0].args.includes('POST'));
      deepEqual(c.pauses, []);
    }
  }
});

test('repeated reads never pass the deadline that a title or a read already has', async () => {
  const late = client(hanging);
  await rejects(async () => late.get('actions/runs/2', 1000));
  deepEqual([late.calls.length, late.calls[0].timeout, late.elapsed()], [1, 1000, 1000]);
  const some = client(http(502), http(502));
  await rejects(async () => some.get('actions/runs/2', 5000), /Command failed/);
  equal(some.calls.length, 2);
  ok(some.elapsed() <= 5000);
  for (const limit of [60000, 30000, 7000]) {
    const c = client(hanging, hanging, hanging);
    await rejects(async () => c.get('actions/runs/2', limit), /Command failed/);
    ok(c.elapsed() <= limit);
  }
});

test('the website job starts no full CI for the metadata pull request and names its own release run', () => {
  const site = readFileSync('.github/release-site.mjs', 'utf8');
  ok(!/ci:run|dispatches/.test(site));
  match(site, /allowReleaseRunId: process\.env\.GITHUB_RUN_ID/);
  match(site, /actor: process\.env\.GITHUB_ACTOR/);
  match(site, /triggering: process\.env\.GITHUB_TRIGGERING_ACTOR/);
  const merge = readFileSync('.github/owner-merge.mjs', 'utf8');
  match(merge, /metadataBranch\(headRef\)/);
  match(merge, /allowReleaseRunId/);
  const workflow = readFileSync('.github/workflows/prepare-release.yml', 'utf8');
  match(workflow.split('\n  website:\n')[1].split('\n  report:\n')[0], /node \.github\/release-site\.mjs/);
});

test('repeated reads cannot use up the requests that the token has in an hour', async () => {
  const c = client(
    ...Array(100)
      .fill([http(502), '{}'])
      .flat(),
    http(502),
  );
  for (let n = 0; n < 100; n++) await c.get('commits/main');
  await rejects(async () => c.get('commits/main'), /Command failed/);
  equal(c.calls.length, 201);
});

test('the controller must still be enabled after accepting the draft and before promotion', async () => {
  for (const [field, reason] of [
    ['controllerState', /prepare-release.yml is enabled/],
    ['targetState', /that release.yml is enabled/],
  ]) {
    const f = fixture();
    f.proof = () => {
      f[field] = 'disabled_manually';
      return evidence;
    };
    await rejects(f.execute(), reason);
    deepEqual(f.calls.map((call) => call.path), dispatches);
  }
});

// What the command gives when GitHub does not know a run.
const notFound = () => Object.assign(new Error('Command failed: gh api'), { status: 1, stderr: 'gh: Not Found (HTTP 404)\n' });
const dispatched = (f) => f.calls.filter((call) => call.path.endsWith('/dispatches')).length;

test('a new run that GitHub cannot show yet is read again by its ID, and nothing is dispatched twice', async () => {
  for (const authorise of ['false', 'true']) {
    const f = fixture();
    f.add(1);
    f.env.AUTHORIZE_PUBLICATION = authorise;
    const waits = [];
    const misses = { 2: 3, 3: 1 };
    f.wait = (ms) => waits.push(ms);
    f.observe = (path) => {
      const id = path.match(/^actions\/runs\/(\d+)$/)?.[1];
      if (misses[id] > 0 && misses[id]--) throw notFound();
    };
    equal((await f.execute()).public, authorise === 'true');
    deepEqual(waits, authorise === 'true' ? [1000, 2000, 4000, 1000] : [1000, 2000, 4000]);
    equal(dispatched(f), authorise === 'true' ? 2 : 1);
    equal(f.calls.length, dispatched(f));
    ok(f.reported.includes('- GitHub showed run 2 only at read 4 after its dispatch'));
  }
});

test('CI and the installers that this controller started may both be unreadable for a moment', async () => {
  const f = live({ 20: installed, 30: green });
  const misses = { 1: 2, 2: 4 };
  f.observe = (path) => {
    const id = path.match(/^actions\/runs\/(\d+)$/)?.[1];
    if (misses[id] > 0 && misses[id]--) throw notFound();
  };
  equal((await f.execute()).public, false);
  deepEqual(f.paths(), dispatches);
  deepEqual(misses, { 1: 0, 2: 0 });
});

test('a new run that stays missing ends the release after one minute, with one dispatch and no other write', async () => {
  const f = fixture();
  f.add(1);
  const waits = [];
  f.wait = (ms) => waits.push(ms);
  f.observe = (path) => {
    if (path === 'actions/runs/2') throw notFound();
  };
  await rejects(f.execute(), (error) => /HTTP 404/.test(error.stderr));
  deepEqual(waits, [1000, 2000, 4000, 8000, 15000, 30000]);
  equal(waits.reduce((sum, ms) => sum + ms), 60000);
  deepEqual(f.calls.map((call) => call.path), [dispatches[1]]);
});

test('the minute for a missing run counts from its dispatch and includes slow answers', async (t) => {
  const f = fixture();
  f.add(1);
  let now = 0;
  t.mock.method(Date, 'now', () => now);
  const waits = [];
  f.wait = (ms) => {
    waits.push(ms);
    now += ms;
  };
  let reads = 0;
  f.observe = (path) => {
    if (path !== 'actions/runs/2') return;
    reads++;
    now += 20000;
    throw notFound();
  };
  await rejects(f.execute(), (error) => /HTTP 404/.test(error.stderr));
  deepEqual(waits, [1000, 2000]);
  equal(reads, 3);
  equal(dispatched(f), 1);
});

test('only a missing run counts as not yet visible, and only one that this controller started and never read', async () => {
  const noWait = (f) => (f.wait = () => fail('Nothing but a new run of this controller may be awaited'));
  // Any other answer about the new run is final at once.
  for (const stderr of ['gh: Forbidden (HTTP 403)\n', 'gh: Gone (HTTP 410)\n', 'gh: Server Error (HTTP 500)\n', '']) {
    const f = fixture();
    f.add(1);
    noWait(f);
    f.observe = (path) => {
      if (path === 'actions/runs/2') throw Object.assign(new Error('Command failed'), { status: 1, stderr });
    };
    await rejects(f.execute(), /Command failed/);
    equal(dispatched(f), 1);
  }
  // A CI run that existed before, and the controller's own run, were never dispatched here.
  for (const id of [1, 99]) {
    const f = fixture();
    f.add(1);
    noWait(f);
    let reads = 0;
    f.observe = (path) => {
      if (path === 'actions/runs/' + id && ++reads) throw notFound();
    };
    await rejects(f.execute(), (error) => /HTTP 404/.test(error.stderr));
    equal(reads, 1);
    equal(f.calls.length, 0);
  }
  // A run that was read once and then disappears is not new any more.
  const f = fixture();
  f.add(1);
  f.env.AUTHORIZE_PUBLICATION = 'false';
  f.afterDispatch = (run) => Object.assign(run, { status: 'in_progress', conclusion: null });
  const waits = [];
  f.wait = (ms) => waits.push(ms);
  let reads = 0;
  f.observe = (path) => {
    if (path === 'actions/runs/2' && ++reads > 1) throw notFound();
  };
  await rejects(f.execute(), (error) => /HTTP 404/.test(error.stderr));
  deepEqual([reads, waits], [2, [30000]]);
  equal(f.calls.length, 1);
});

test('a failed, cancelled or stale draft run ends the release without a second dispatch or a repetition', async () => {
  for (const [change, problem] of [
    // A person cancelled it. No machine was missing.
    [(run, f) => ((run.conclusion = 'cancelled'), (f.edit = (jobs, id) => id === 2 && (jobs[2].conclusion = 'cancelled'))), /without a confirmed temporary cause/],
    [(run, f) => ((run.conclusion = 'failure'), (f.edit = (jobs, id) => id === 2 && Object.assign(jobs[0], { conclusion: 'failure', runner_id: 7 }))), /without a confirmed temporary cause/],
    [(run) => (run.conclusion = 'timed_out'), /without a confirmed temporary cause/],
    // The answer is about another commit, another repository or another attempt.
    [(run) => (run.head_sha = 'c'.repeat(40)), /Unexpected workflow run/],
    [(run) => (run.head_repository = { full_name: 'other/QuireHut' }), /Unexpected workflow run/],
    [(run) => (run.run_attempt = 2), /actor or attempt/],
  ]) {
    const f = fixture();
    f.add(1);
    f.env.AUTHORIZE_PUBLICATION = 'false';
    f.afterDispatch = (run) => {
      delete f.release;
      change(run, f);
    };
    await rejects(f.execute(), problem);
    equal(f.calls.length, 1, String(problem));
    equal(f.checks.length, 0);
  }
});

test('a dispatch without a clear answer is never sent again, and the next controller starts no second build beside it', async () => {
  for (const answer of [() => ({}), () => null, () => ({ workflow_run_id: '2' }), () => ({ workflow_run_id: 0 }), (run) => ({ run_id: run.id })]) {
    const f = fixture();
    f.add(1);
    f.answer = answer;
    f.wait = () => fail('An unclear dispatch is not waited for');
    await rejects(f.execute(), /Ambiguous dispatch/);
    equal(f.calls.length, 1);
  }

  // The answer was lost, but GitHub started the run. Its controller ends, so that run can write nothing.
  const f = fixture();
  f.add(1);
  f.env.AUTHORIZE_PUBLICATION = 'false';
  f.afterDispatch = (run) => {
    Object.assign(run, { status: 'in_progress', conclusion: null });
    delete f.release;
    throw Object.assign(new Error('Command failed'), { code: 'ETIMEDOUT' });
  };
  await rejects(f.execute(), /Command failed/);
  equal(f.calls.length, 1);

  // The owner starts again while that run is still at work. The new controller waits for exactly that run.
  delete f.afterDispatch;
  f.env.GITHUB_RUN_ID = '100';
  const waits = [];
  f.wait = (ms) => {
    waits.push(ms);
    Object.assign(f.runs.find((r) => r.id === 2), { status: 'completed', conclusion: 'failure' });
  };
  await rejects(f.execute(), /Release run failed\. No automatic replay/);
  deepEqual(waits, [30000]);
  equal(f.calls.length, 1);
  deepEqual([...f.failures.values()].map((failure) => [failure.mode, failure.run]), [['existing', 2]]);

  // Once nothing is active and nothing was written, one new draft is built for the same commit.
  f.runs.find((r) => r.id === 2).id = 5;
  f.env.GITHUB_RUN_ID = '101';
  f.wait = () => {};
  equal((await f.execute()).public, false);
  deepEqual(f.calls.map((call) => call.inputs.controller), ['99', '101']);
});

test('a second controller uses the draft that another one left and never builds beside a run at work', async () => {
  // The first controller wrote its draft and ended before it could check it.
  const f = fixture();
  f.add(1);
  const first = f.add(2);
  f.env.GITHUB_RUN_ID = '100';
  f.env.AUTHORIZE_PUBLICATION = 'false';
  equal((await f.execute()).draft_run, 2);
  equal(f.calls.length, 0);
  equal(f.checks.length, 1);

  // A draft run is still building. Whoever started it, the second controller waits for it and builds nothing.
  Object.assign(first, { status: 'in_progress', conclusion: null });
  const draft = f.release;
  delete f.release;
  f.wait = () => {
    Object.assign(first, { status: 'completed', conclusion: 'success' });
    f.release = draft;
  };
  equal((await f.execute()).draft_run, 2);
  equal(f.calls.length, 0);

  // Two runs at work at once are more than one controller can have started.
  Object.assign(first, { status: 'in_progress', conclusion: null });
  f.runs.unshift({ ...first, id: 6 });
  f.wait = () => fail('Nothing is awaited when the state is unclear');
  await rejects(f.execute(), /Multiple release operations are in progress/);
  equal(f.calls.length, 0);
});

test('one controller at a time, one draft build at a time and one writer at a time', () => {
  const controller = readFileSync('.github/workflows/prepare-release.yml', 'utf8');
  // Every start of the controller on main shares one group, so a second one waits until the first has ended.
  match(controller, /\nconcurrency:\n  group: prepare-release-\$\{\{ github\.repository \}\}-\$\{\{ github\.ref \}\}\n  cancel-in-progress: false\n/);
  match(controller, /github\.ref == 'refs\/heads\/main'/);
  // Two drafts of main never build side by side, and a draft is never cancelled by a later one.
  match(
    release,
    /\nconcurrency:\n  group: release-\$\{\{ github\.ref \}\}-\$\{\{ inputs\.publish && 'promote' \|\| inputs\.draft && 'draft' \|\| inputs\.intel && 'trial-intel' \|\| 'trial' \}\}\n  cancel-in-progress: \$\{\{ !inputs\.draft && !inputs\.publish \}\}\n/,
  );
  for (const name of ['draft', 'publish']) match(section(name), /\n    concurrency: \{ group: release-write, cancel-in-progress: false \}\n/);
  // Inside that group the draft job asks its controller again and looks for a release before it creates one.
  const write = section('draft').split('- name: Make the draft after checking main again')[1];
  const order = ['node .github/release-authority.mjs', 'A release for $tag already exists', 'node .github/automation.mjs', 'gh release create'];
  deepEqual([...order].sort((a, b) => write.indexOf(a) - write.indexOf(b)), order);
  ok(order.every((text) => write.includes(text)));
});

const failed404 = () => Object.assign(notFound(), { request: 'actions/runs/52601326452' });
const controllerEnv = { RELEASE_VERSION: '1.3.0', GITHUB_RUN_ID: '99' };
const root = 'https://github.com/' + repo;

test('the first lines of the summary say whether the version is public, also for a run that failed', () => {
  const first = (options) => outcome({ env: controllerEnv, ...options }).lines[0];
  equal(first({ state: 'public' }), '## QuireHut v1.3.0 is public');
  equal(first({ state: 'draft' }), '## QuireHut v1.3.0 is NOT public: a verified private draft is ready');
  const error = new AssertionError({ message: 'Main moved. The frozen release cannot continue' });
  equal(first({ state: 'absent', error }), '## QuireHut v1.3.0 is NOT public: no release and no draft exist');
  equal(first({ state: 'draft', error }), '## QuireHut v1.3.0 is NOT public: a private draft exists, and this run did not accept it');
  equal(first({ state: 'unknown', error }), '## QuireHut v1.3.0 is NOT confirmed public: the releases could not be read');
  // The version was published, by this run or by hand, and the run failed afterwards.
  const published = outcome({ env: controllerEnv, state: 'public', error });
  equal(published.lines[0], '## QuireHut v1.3.0 is public, but this run failed');
  ok(published.lines.includes('- [Release page](' + root + '/releases/tag/v1.3.0)'));
  match(published.outputs.next_action, /^Do not release this version again/);
  equal(outcome({ env: controllerEnv, state: 'public' }).lines[2], '- [Release page](' + root + '/releases/tag/v1.3.0), checked again after publication');
  // A version that is not one names nothing and links to the list.
  equal(first({ env: { RELEASE_VERSION: '1.3.0](http://example.test)' }, state: 'unknown', error }).slice(0, 25), '## The requested version ');
});

test('a failed run names its first failure, the affected job with a link and the next action', () => {
  // The controller could not read the run that it had just started.
  const unread = outcome({ env: controllerEnv, state: 'absent', error: failed404() });
  deepEqual(unread.lines.slice(2, 4), [
    '- First failure: GitHub gave no usable answer (HTTP 404) for actions/runs/52601326452',
    '- Affected job: [prepare in this run](' + root + '/actions/runs/99)',
  ]);
  match(unread.lines[4], /^- Next action: GitHub gave no clear answer, and nothing was sent a second time\./);
  deepEqual(Object.keys(unread.outputs), ['outcome', 'failure', 'failed_job', 'failed_url', 'next_action']);

  // A job of CI failed for a reason that is not temporary.
  const where = { mode: 'ci', run: 5, attempt: 1, job: { id: 7, name: 'test (windows-2022, false)', step: 'Rust tests' } };
  const error = new AssertionError({ message: 'Run failed without a confirmed temporary cause' });
  const broken = outcome({ env: controllerEnv, state: 'absent', error, where });
  equal(broken.outputs.failure, 'Run failed without a confirmed temporary cause');
  equal(broken.outputs.failed_job, 'test (windows-2022, false), step Rust tests in ci run 5');
  equal(broken.outputs.failed_url, root + '/actions/runs/5/job/7');
  match(broken.outputs.next_action, /^Open the job above and read its first error\./);

  // A promotion is never tried again, whatever stopped it.
  const promotion = outcome({ env: controllerEnv, state: 'draft', error, where: { mode: 'publish', run: 8, job: { id: 9, name: 'publish' } } });
  match(promotion.outputs.next_action, /^Publication is never repeated automatically\./);
  equal(promotion.outputs.failed_job, 'publish in release run (promotion) 8');
  match(outcome({ env: controllerEnv, state: 'absent', error: new AssertionError({ message: 'Main moved. The frozen release cannot continue' }) }).outputs.next_action, /^main has a new commit\./);
  match(outcome({ env: controllerEnv, state: 'draft', error: new Error('No matching successful draft run. Refusing to rebuild') }).outputs.next_action, /^A private draft exists\./);
});

test('nothing that a server or a job said can form a link, a command or a second line in the summary', () => {
  const text = 'bad [link](http://example.test) `code` <b> ::error::x\n## Second line ${{ secrets.X }}';
  const error = new Error(text);
  const where = { mode: 'ci', run: 5, job: { id: 7, name: text, step: text } };
  const { lines, outputs } = outcome({ env: controllerEnv, state: 'absent', error, where });
  for (const value of [...Object.values(outputs), ...lines.slice(2, 4)]) {
    const words = String(value).replace(/\]?\(?https:\/\/github\.com\/golam-sorwar\/QuireHut\/actions\/runs\/5\/job\/7\)?$/, '');
    ok(!/[\n\r`<>{}$\]#]|:\/\//.test(words), value);
    ok(!words.includes('Second line'));
  }
  equal(outputs.failed_url, root + '/actions/runs/5/job/7');
  // A place that is not a run of this repository is not linked.
  for (const bad of [{ mode: 'ci', run: '5/../../x' }, { mode: 'other', run: 5 }, { mode: 'ci', run: 5, job: { id: 'x', name: 'n' } }]) {
    const url = outcome({ env: controllerEnv, state: 'absent', error, where: bad }).outputs.failed_url;
    ok([root + '/actions/runs/99', root + '/actions/runs/5'].includes(url), url);
  }
  // The values of a check that failed without words of its own stay in the log.
  let generated;
  try {
    equal('secret value', 'other');
  } catch (caught) {
    generated = caught;
  }
  equal(outcome({ env: controllerEnv, state: 'absent', error: generated }).outputs.failure, 'A check failed. The log of the job prepare shows its values');
});

test('the state of the release is read once and an unclear answer is never taken for an absent release', async () => {
  const tag = (draft, name = 'v1.3.0') => ({ tag_name: name, draft });
  const ask = (answer) => releaseState(() => answer, '1.3.0');
  equal(await ask([tag(false), tag(true, 'v1.2.0')]), 'public');
  equal(await ask([tag(true)]), 'draft');
  equal(await ask([tag(true), tag(false)]), 'public');
  equal(await ask([tag(false, 'v1.2.0')]), 'absent');
  equal(await ask([]), 'absent');
  for (const answer of [null, {}, 'text', [tag(undefined)], Array(100).fill(tag(false, 'v0.1.0'))]) equal(await ask(answer), 'unknown');
  equal(await releaseState(() => Promise.reject(new Error('HTTP 502')), '1.3.0'), 'unknown');
  equal(await releaseState(() => fail('A version that is not one is not looked up'), '1.3'), 'unknown');
  let reads = 0;
  await releaseState((path) => (reads++, equal(path, 'releases?per_page=100'), []), '1.3.0');
  equal(reads, 1);
});

// A stand-in for a command. It notes how it was called and answers as the test says.
function stand(t, commands) {
  const cwd = mkdtempSync(join(tmpdir(), 'outcome-'));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  mkdirSync(join(cwd, 'bin'));
  for (const [name, body] of Object.entries(commands))
    writeFileSync(join(cwd, 'bin', name), '#!/usr/bin/env bash\necho "' + name + ' $*" >> "$CALLS"\n' + body + '\n', { mode: 0o755 });
  return (script, env, options = {}) => {
    for (const file of ['summary', 'output', 'calls']) writeFileSync(join(cwd, file), '');
    const { status, stderr } = spawnSync(script[0], script.slice(1), {
      encoding: 'utf8',
      ...options,
      env: {
        PATH: join(cwd, 'bin') + delimiter + process.env.PATH,
        GITHUB_REPOSITORY: repo,
        GITHUB_RUN_ID: '99',
        GITHUB_STEP_SUMMARY: join(cwd, 'summary'),
        GITHUB_OUTPUT: join(cwd, 'output'),
        CALLS: join(cwd, 'calls'),
        ...env,
      },
    });
    const text = (file) => readFileSync(join(cwd, file), 'utf8');
    return { status, stderr, summary: text('summary').split('\n'), output: text('output'), calls: text('calls').trim().split('\n') };
  };
}

test('the controller writes its verdict first and reports it, whatever ended the run', (t) => {
  // GitHub knows nothing in the first case. In the second the version is public and one read fails.
  const run = stand(t, {
    git: 'echo "$GITHUB_SHA"',
    gh: 'if [[ "$*" == *releases\\?per_page=100 && -n "$RELEASES" ]]; then echo "$RELEASES"; exit; fi\necho "gh: Not Found (HTTP 404)" >&2\nexit 1',
  });
  const env = { ...fixture().env, GH_TOKEN: 'none' };
  const controller = [process.execPath, '.github/prepare-release.mjs'];
  const unread = run(controller, env);
  equal(unread.status, 1);
  equal(unread.summary[0], '## QuireHut v' + version + ' is NOT confirmed public: the releases could not be read');
  ok(unread.summary.includes('- First failure: GitHub gave no usable answer (HTTP 404) for commits/main'));
  ok(unread.summary.includes('- Affected job: [prepare in this run](' + root + '/actions/runs/99)'));
  // What the run did follows the verdict and is not lost.
  ok(unread.summary.indexOf('### What this run did') < unread.summary.indexOf('## QuireHut v' + version + ' at ' + sha));
  match(unread.output, /^outcome=unknown\nfailure=GitHub gave no usable answer \(HTTP 404\) for commits\/main\nfailed_job=prepare in this run\nfailed_url=\S+\nnext_action=[^\n]+\n$/);
  // The outputs that start the website job belong to a run that succeeded.
  ok(!/^(?:public|version|sha|release_id|draft_run|manifest)=/m.test(unread.output));
  ok(unread.calls.every((call) => !/POST|--method|--input/.test(call)));

  const published = run(controller, { ...env, RELEASES: JSON.stringify([{ tag_name: 'v' + version, draft: false }]) });
  equal(published.status, 1);
  equal(published.summary[0], '## QuireHut v' + version + ' is public, but this run failed');
  equal(published.summary[2], '- [Release page](' + root + '/releases/tag/v' + version + ')');
  match(published.output, /^outcome=public\n/);
  ok(!/^public=/m.test(published.output));
});

const controllerWorkflow = readFileSync('.github/workflows/prepare-release.yml', 'utf8');
const reportJob = controllerWorkflow.split('\n  report:\n')[1];

test('the report job needs no permission and no secret, and the other jobs keep exactly theirs', () => {
  match(reportJob, /^    needs: \[prepare, website\]\n    if: always\(\) && needs\.prepare\.result != 'skipped'\n    permissions: \{\}\n/);
  ok(!/secrets\.|github\.token|GH_TOKEN|GITHUB_TOKEN|gh api|gh release|--request|-X |--data|-d /.test(reportJob));
  // One look at a public address, and nothing is sent with it.
  deepEqual(reportJob.match(/\bcurl\b[^\n]*/g).length, 1);
  match(reportJob, /curl -q -sS -o \/dev\/null --max-time 20 --retry 2 -w '%\{http_code\}' \\\n +"\$site\/releases\/download\/v\$REQUESTED\/SHA256SUMS\.txt"/);
  deepEqual(
    [...controllerWorkflow.matchAll(/^ {4}permissions:(?: \{\})?\n((?: {6}.+\n)*)/gm)].map((m) => m[1].replaceAll(/^ +#.*\n/gm, '').trim().split(/\n +/)),
    [['actions: write', 'checks: read', 'contents: write'], ['contents: read'], ['']],
  );
  match(controllerWorkflow, /^permissions: \{\}$/m);
  // The website job starts as before, only for a run that succeeded and made the version public.
  match(controllerWorkflow, /\n    if: needs\.prepare\.outputs\.public == 'true' && inputs\.publish && github\.triggering_actor == github\.repository_owner\n/);
});

test('the report says plainly whether the version is public, for every way a run can end', (t) => {
  const script = reportJob.split('        run: |\n')[1].replaceAll(/^ {10}/gm, '');
  const run = stand(t, { curl: '[[ "$CODE" != fail ]] || exit 7\nprintf %s "$CODE"' });
  const report = (env) => {
    const result = run(['bash', '-e', '-c', script], { REQUESTED: '1.2.3', ASKED: 'true', WEBSITE: 'skipped', CODE: '404', ...env });
    equal(result.status, 0, result.stderr);
    return result;
  };
  const link = '- [Release page](' + root + '/releases/tag/v1.2.3)';
  const values = { SHA: sha, DRAFT: '7', RELEASE: '4', MANIFEST: digest };

  const published = report({ PREPARE: 'success', OUTCOME: 'public', WEBSITE: 'success', CODE: '302', ...values });
  deepEqual(published.summary.slice(0, 3), ['## QuireHut v1.2.3 is public', '', link]);
  ok(published.summary.includes('- Download page: updated and checked'));
  ok(published.calls[0].endsWith(root + '/releases/download/v1.2.3/SHA256SUMS.txt'));

  // The public address may lag behind what the controller read with its token.
  equal(report({ PREPARE: 'success', OUTCOME: 'public', WEBSITE: 'failure', ...values }).summary[0], '## QuireHut v1.2.3 is public');
  const site = report({ PREPARE: 'success', OUTCOME: 'public', WEBSITE: 'failure', ...values }).summary;
  ok(site.includes('- Download page: NOT updated (failure)'));
  ok(site.some((line) => line.startsWith('- Next action for the download page: choose Re-run failed jobs')));

  const draft = report({ PREPARE: 'success', OUTCOME: 'draft', ASKED: 'false', ...values }).summary;
  equal(draft[0], '## QuireHut v1.2.3 is NOT public: a verified private draft is ready');
  ok(draft.includes('- Publication was not asked for in this run.'));
  ok(draft.includes('- Download page: not started, because this run published nothing'));

  // The controller could not read the run that it had just started.
  const failure = {
    PREPARE: 'failure',
    FAILURE: 'GitHub gave no usable answer (HTTP 404) for actions/runs/52601326452',
    FAILED_JOB: 'prepare in this run',
    FAILED_URL: root + '/actions/runs/99',
    NEXT_ACTION: 'GitHub gave no clear answer, and nothing was sent a second time.',
  };
  deepEqual(report({ ...failure, OUTCOME: 'absent' }).summary.slice(0, 5), [
    '## QuireHut v1.2.3 is NOT public: no release and no draft exist',
    '',
    '- First failure: GitHub gave no usable answer (HTTP 404) for actions/runs/52601326452 ',
    '- Affected job: [prepare in this run ](' + root + '/actions/runs/99)',
    '- Next action: GitHub gave no clear answer, and nothing was sent a second time. ',
  ]);
  equal(report({ ...failure, OUTCOME: 'draft' }).summary[0], '## QuireHut v1.2.3 is NOT public: a private draft exists, and this run did not accept it');

  // The owner published by hand after an earlier controller had failed. The run is red and the version is public.
  for (const state of ['draft', 'absent', 'unknown', '']) {
    const late = report({ ...failure, OUTCOME: state, CODE: '302' }).summary;
    deepEqual(late.slice(0, 3), ['## QuireHut v1.2.3 is public, but this run did not end well (failure)', '', link]);
    ok(late.includes('- Download page: NOT updated, because this run did not finish its checks of the release'));
  }
  equal(report({ ...failure, OUTCOME: 'public', CODE: 'fail' }).summary[0], '## QuireHut v1.2.3 is public, but this run did not end well (failure)');

  // A cancelled controller reports nothing. The look at the public address still gives an answer.
  const cancelled = report({ PREPARE: 'cancelled' }).summary;
  equal(cancelled[0], '## QuireHut v1.2.3 is NOT public');
  ok(cancelled.includes('- First failure: the job prepare ended (cancelled) before it could report. It was cancelled or ran out of time.'));
  ok(cancelled.includes('- Affected job: [prepare in this run](' + root + '/actions/runs/99)'));
  ok(cancelled.some((line) => line.startsWith('- Next action: open [Actions](' + root + '/actions). A release run that this run started cannot write a draft now.')));
  for (const code of ['fail', '500', '000', '']) {
    const blind = report({ PREPARE: 'cancelled', CODE: code }).summary;
    equal(blind[0], '## QuireHut v1.2.3 is NOT confirmed public: nobody could read the release');
    equal(blind[2], '- Look at the [releases](' + root + '/releases) before anything else.');
  }

  // Nothing that was typed or reported can form a link or a heading, and a wrong address is not followed.
  const hostile = report({
    ...failure,
    REQUESTED: '1.2.3](http://example.test)',
    OUTCOME: 'public](x)',
    FAILURE: 'a [link](http://example.test) `x` <b>\n## heading',
    FAILED_JOB: 'job](http://example.test)',
    FAILED_URL: 'https://example.test/actions/runs/5',
    NEXT_ACTION: '$(touch hacked) ${{ secrets.X }}',
  });
  equal(hostile.summary[0], '## The requested version is NOT confirmed public: nobody could read the release');
  deepEqual(hostile.calls, ['']);
  const body = hostile.summary.slice(1).join('\n');
  ok(!/:\/\/example|\]\(http:|`|<b>|#|\$\(|\{\{/.test(body), body);
  ok(hostile.summary.includes('- Affected job: [prepare in this run](' + root + '/actions/runs/99)'));
});

test('a promotion ends by reading whether the version is public, and that step writes nothing', (t) => {
  const steps = section('publish').split('\n      - ');
  const last = steps.at(-1);
  match(last, /^name: Say whether the version is public\n        if: always\(\)\n/);
  // It comes after the step that publishes and is the only one that runs after a failure.
  ok(steps.at(-2).includes('scripts/publish.sh all'));
  equal(steps.filter((step) => /\n        if: /.test(step)).length, 1);
  const script = last.split('        run: |\n')[1].replaceAll(/^ {10}/gm, '');
  ok(!/PATCH|POST|DELETE|--method|-X |release (?:create|edit|upload|delete)|gh api/.test(script));
  const run = stand(t, { gh: '[[ "$LIST" != fail ]] || exit 1\necho "$LIST"' });
  const cwd = mkdtempSync(join(tmpdir(), 'promotion-'));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  mkdirSync(join(cwd, 'apps/desktop'), { recursive: true });
  writeFileSync(join(cwd, 'apps/desktop/package.json'), '{"version":"1.2.3"}');
  const say = (LIST, RESULT, at = cwd) => {
    const result = run(['bash', '-e', '-c', script], { LIST, RESULT, GH_TOKEN: 'none' }, { cwd: at });
    equal(result.status, 0, result.stderr);
    return result;
  };
  const list = (...rows) => JSON.stringify(rows.map(([tagName, isDraft]) => ({ tagName, isDraft })));
  const published = say(list(['v1.2.3', false], ['v1.2.2', false]), 'success');
  deepEqual(published.summary, ['## QuireHut v1.2.3 is public', '', '- [Release page](' + root + '/releases/tag/v1.2.3)', '']);
  deepEqual(published.calls, ['gh release list --limit 100 --json tagName,isDraft']);
  // The job failed after the version had become public.
  const late = say(list(['v1.2.3', false]), 'failure').summary;
  equal(late[0], '## QuireHut v1.2.3 is public');
  ok(late.some((line) => line.startsWith('- This job did not end well (failure).')));
  ok(late.includes('- Next action: check the tag and the public files now. Do not publish this version again.'));
  const kept = say(list(['v1.2.3', true]), 'failure').summary;
  equal(kept[0], '## QuireHut v1.2.3 is NOT public: its draft is still private');
  ok(kept.some((line) => line.startsWith('- Next action: read that first error. Publication is never repeated automatically.')));
  equal(say(list(['v1.2.2', false]), 'cancelled').summary[0], '## QuireHut v1.2.3 is NOT public: no release and no draft exist');
  for (const unreadable of ['fail', '{', '', JSON.stringify(Array(100).fill({ tagName: 'v0.1.0', isDraft: false }))])
    equal(say(unreadable, 'failure').summary[0], '## QuireHut v1.2.3 is NOT confirmed public: the releases could not be read');
  // Without the checkout there is no version to name.
  const empty = mkdtempSync(join(tmpdir(), 'promotion-'));
  t.after(() => rmSync(empty, { recursive: true, force: true }));
  const nameless = say(list(['v1.2.3', false]), 'failure', empty);
  equal(nameless.summary[0], '## This version is NOT confirmed public: the releases could not be read');
  deepEqual(nameless.calls, ['']);
});
