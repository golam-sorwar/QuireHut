// Says in the summary of the job "CI result" what failed first, where, and what to do next.
//   node .github/ci-result.mjs
// CHECKS holds the results of the jobs that CI result needs, and GATE the outcome of the step that decides.
// This file decides nothing: the step before it has the verdict, and whatever goes wrong here is only a warning.
import { execFileSync } from 'node:child_process';
import { appendFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

/** The job that decides, and the jobs that only clean caches, never count as a failure of their own. */
const aside = (name) => name === 'CI result' || /^caches(?:$|[ -])/.test(name);
const bad = (conclusion) => ['failure', 'cancelled', 'timed_out'].includes(conclusion);
/** Names come from the workflow. A bar, a bracket or a line break in one must not break the table or add a link. */
const plain = (text) =>
  String(text ?? '')
    .replace(/[|`\r\n<>[\]]/g, ' ')
    .replace(/\s+/g, ' ')
    .trim()
    .slice(0, 200);

/**
 * What to do after a failed step. The first pattern that fits the step wins, so the narrow ones come first.
 * Every answer names something a person can run or read without opening another document.
 */
const advice = [
  [/^Check the title/, 'Correct the title of the pull request. The quick checks then run again.'],
  [
    /^Decide pull request admission|admission decision/,
    'CI did not accept this request. The step name says why. Change that, then apply `ci:run` again.',
  ],
  [
    /^Select checks/,
    'The commit is not the one that was asked for, or the changes could not be read. Start CI again on the current commit.',
  ],
  [
    /^Repository rules/,
    'Run `node scripts/rules.mjs` and `node --test .github/*.test.mjs tests/fixtures/*.test.mjs`, and fix what they name.',
  ],
  [/^Verify the release safeguards/, 'Run `bash scripts/test-publish.sh` and fix the first check it refuses.'],
  [/^(?:Check formatting|Formatting)$/, 'Run `cargo fmt`, commit the result, and start CI on the new commit.'],
  [/^Check regression test names/, 'Run `sh scripts/test.sh --names` and rename the tests it lists.'],
  [/^Check frontend build/, 'In `apps/desktop` run `pnpm build && pnpm test && pnpm format:check` and fix the first error.'],
  [/^Clippy for the other systems/, 'Run `node scripts/platform-clippy.mjs`. It names the system and the lint.'],
  [/^Clippy$/, 'Run `cargo check-all` on that system and fix the first warning in the log. `allow` is not a fix.'],
  [
    /^Build the (?:programs|tests)/,
    'The code did not compile on that system. Fix the first `error` in the log. `scripts/test.sh` builds the same.',
  ],
  [
    /^Rust tests$/,
    'The table of tasks at the end of this step names the one that failed. For a Rust test search the log for `FAIL` and run it alone: `cargo test --locked -p <crate> <name>`.',
  ],
  [
    /^Browser workflows$/,
    'The table of tasks at the end of this step names the one that failed, and the log above it names the workflow. Run it alone: `node tests/ui/run.mjs <name>`.',
  ],
  [
    /^Check platform-specific desktop behaviour/,
    'Run `pnpm test` in `apps/desktop` and `node --test tests/fixtures/packaging.test.mjs` on that system.',
  ],
  [/^Check fixtures/, 'A checker that the tests need is missing or is the wrong one. The log names it.'],
  [
    /mirror|Linux packages|libraries and checkers|[Cc]heckers$|^Compiler tools|^Test runner|media engine|^Browser|setup\.mjs|models|^Python packages|checkout|setup-|download-artifact|rust-cache|rustup/,
    'A download or an installation failed. Nothing was tested. Run the failed jobs again; **Recover interrupted CI** does that by itself for a fault it knows.',
  ],
];

/** The failed jobs, the ones with a failed step first and among those the one that failed first. */
export function failures(jobs) {
  const found = [];
  for (const job of Array.isArray(jobs) ? jobs : []) {
    if (!job || typeof job.name !== 'string' || aside(job.name) || !bad(job.conclusion)) continue;
    const steps = Array.isArray(job.steps) ? job.steps : [];
    const step = steps.find((s) => s?.conclusion === 'failure') ?? steps.find((s) => bad(s?.conclusion)) ?? null;
    const idle = !steps.length && !job.runner_id && !job.runner_name;
    const kind = idle
      ? 'no-runner'
      : step?.conclusion === 'failure'
        ? 'step'
        : job.conclusion === 'timed_out'
          ? 'timed-out'
          : 'stopped';
    const at = Date.parse(step?.completed_at ?? job.completed_at ?? '') || Infinity;
    found.push({ job, step, kind, at });
  }
  const rank = { step: 0, 'timed-out': 1, stopped: 2, 'no-runner': 3 };
  return found.sort((a, b) => rank[a.kind] - rank[b.kind] || a.at - b.at);
}

function nextAction({ step, kind }) {
  if (kind === 'no-runner')
    return 'GitHub assigned no machine, so nothing ran. **Recover interrupted CI** repeats such a job by itself. Otherwise choose **Re-run failed jobs**.';
  if (kind === 'timed-out')
    return 'The job ran out of time. Open the log at the last step that started, and run the failed jobs again only if that step was waiting for a download.';
  if (kind === 'stopped')
    return 'The job was stopped before it ended. If nobody cancelled it on purpose, choose **Re-run failed jobs**.';
  return (
    advice.find(([pattern]) => pattern.test(step.name))?.[1] ??
    'Open the log at the failed step and fix the first error it shows.'
  );
}

const linkOf = ({ job, step }) =>
  typeof job.html_url === 'string' && job.html_url.startsWith('https://github.com/')
    ? job.html_url + (Number.isSafeInteger(step?.number) ? `#step:${step.number}:1` : '')
    : null;

/** The text for the summary. `needs` is what GitHub gives the job, `jobs` the list of the run or null. */
export function summary({ needs = {}, jobs = null, gate = '', event = '' } = {}) {
  const lines = [];
  const results = Object.entries(needs).map(([name, value]) => [name, String(value?.result ?? 'unknown')]);
  const refused = results.filter(([, result]) => bad(result)).map(([name]) => name);
  const found = failures(jobs);
  if (gate === 'success' && !found.length && !refused.length) {
    lines.push('### CI result: every required check passed', '');
    return lines.join('\n') + '\n';
  }
  lines.push('### CI result: failed', '');
  if (found.length) {
    const [first, ...others] = found;
    const link = linkOf(first);
    lines.push(
      '| First failure | |',
      '| --- | --- |',
      `| Job | ${plain(first.job.name)} (${plain(first.job.conclusion)}) |`,
      `| Step | ${first.step ? plain(first.step.name) : 'none started'} |`,
      `| Log | ${link ? `[open the job at this step](${link})` : 'see the job in the list on the left'} |`,
      `| Next | ${nextAction(first)} |`,
      '',
    );
    if (others.length) {
      lines.push('Other jobs that did not pass:', '');
      for (const other of others) {
        const where = linkOf(other);
        const name = `${plain(other.job.name)} (${plain(other.job.conclusion)})`;
        lines.push(
          `- ${where ? `[${name}](${where})` : name}${other.step ? `, step ${plain(other.step.name)}` : ', no step started'}`,
        );
      }
      lines.push('');
    }
  } else if (refused.length) {
    // The list of jobs could not be read, so only the results that GitHub passed to this job are known.
    lines.push(`These checks did not pass: ${refused.map(plain).join(', ')}. Open them in the list on the left.`, '');
  } else {
    // No job failed, but the deciding step refused: a check that this route requires did not run, or one ran that must not.
    lines.push(
      'No job failed, but a check that this run requires did not run, or one ran that must not. Compare the results below with the route.',
      '',
      '| Check | Result |',
      '| --- | --- |',
      ...results.map(([name, result]) => `| ${plain(name)} | ${plain(result)} |`),
      '',
    );
  }
  lines.push(
    event === 'workflow_dispatch'
      ? 'A fix of the code goes through a new pull request. CI then starts again on the new commit of `main`.'
      : 'After a fix, push once and apply `ci:run` again when the owner asks for a full run.',
    '',
  );
  return lines.join('\n') + '\n';
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const { CHECKS, GATE, EVENT, GITHUB_REPOSITORY, GITHUB_RUN_ID, GITHUB_RUN_ATTEMPT, GITHUB_STEP_SUMMARY } = process.env;
    let jobs = null;
    try {
      const path = `repos/${GITHUB_REPOSITORY}/actions/runs/${GITHUB_RUN_ID}/attempts/${GITHUB_RUN_ATTEMPT}/jobs?per_page=100`;
      jobs = JSON.parse(
        execFileSync('gh', ['api', path], { encoding: 'utf8', stdio: 'pipe', maxBuffer: 8 << 20, timeout: 30_000 }),
      ).jobs;
    } catch {
      console.log('::warning::The jobs of this run could not be read. The summary names only the checks that failed.');
    }
    const text = summary({ needs: JSON.parse(CHECKS || '{}'), jobs, gate: GATE, event: EVENT });
    if (GITHUB_STEP_SUMMARY) appendFileSync(GITHUB_STEP_SUMMARY, text);
    console.log(text);
  } catch {
    // The error can hold what a server answered. The log needs only what it means.
    console.log('::warning::The summary of the first failure could not be written. The verdict of the step before stays.');
  }
}
