import { test } from 'node:test';
import { deepEqual, equal, fail, match, notEqual, ok, rejects, throws } from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, dirname, join } from 'node:path';
import { github, prepare, requiredJobs } from './prepare-release.mjs';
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
  const state = { sha, calls, runs, checks, env, artifacts: [] };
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
      display_title: id === 1 ? 'ci' : id === 2 ? 'Prepare private draft' : 'Promote draft 4',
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
    if (path.endsWith('/rerun')) {
      const run = runs[0];
      run.run_attempt++;
      run.conclusion = 'success';
      state.release = state.saved;
      state.afterRerun?.(run);
      return;
    }
    const run = add(path.includes('ci.yml') ? 1 : body.inputs.publish === 'true' ? 3 : 2);
    state.afterDispatch?.(run);
    return { workflow_run_id: run.id };
  }
  state.execute = () =>
    prepare(env, {
      get,
      post,
      wait: (ms) => state.wait?.(ms),
      report: () => {},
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

test('the list of required CI jobs has seven names and a shorter list stops the release', (t) => {
  const names = requiredJobs('ci');
  deepEqual(names, [
    'CI result',
    'preflight',
    'lint (ubuntu-24.04, --features ff-worker/heif)',
    'lint (windows-2022)',
    'test (ubuntu-24.04, true, linux-x64)',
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
  equal(count(gates), 7);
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
  const real = [job('result').match(/^    name: (.+)$/m)[1], 'preflight', ...lint.map(([name]) => name), ...names('test', test)];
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

test('a CI run that recovers from a missing Mac still leads to one draft from the same installers', async () => {
  const f = live({
    5: missingMac,
    8: (f) => {
      f.run(1).run_attempt++;
      f.busy(f.run(1));
    },
    20: installed,
    33: green,
  });
  equal((await f.execute()).public, false);
  deepEqual(f.paths(), dispatches);
  equal(f.ended, 33);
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
