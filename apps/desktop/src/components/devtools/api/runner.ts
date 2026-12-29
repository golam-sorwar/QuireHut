import { call } from '@/lib/bridge';
import type { ApiProject } from '@/bindings/ApiProject';
import type { ApiRequest } from '@/bindings/ApiRequest';
import { checkedReply, evaluate, withCaptured, type Reply } from './checks';
import { sendApi } from './dispatch';
import { pastedField, prepare, readyRequest, projectProblem, sensitive, type Secrets, type VisibleRequest } from './request';
import { basicSignIns, readerOf } from './variables';

export function rearrange(project: ApiProject, from: number, to?: number) {
  function move<T>(list: T[] | undefined, blank: () => T) {
    if (!list) return;
    while (list.length < project.requests.length) list.push(blank());
    const [item] = list.splice(from, 1);
    if (to !== undefined) list.splice(to, 0, item!);
  }
  move(project.folders, () => []);
  move(project.checks, () => []);
  move(project.requests, () => {
    throw Error('Missing request');
  });
}

export function sendLocal(
  request: ApiRequest,
  secrets: string[],
  operation: string = crypto.randomUUID(),
  environment = 'Local',
) {
  return sendApi(request, secrets, operation, environment);
}

export interface RunResult {
  row: number;
  index: number;
  ok: boolean;
  status: number;
  elapsed: number;
  problem: string;
}
type Row = Record<string, string>;
export const runLimit = 10000;
function limits(rows: Row[], indices: number[], parallel: number) {
  if (
    !Number.isInteger(parallel) ||
    parallel < 1 ||
    parallel > 50 ||
    !rows.length ||
    !indices.length ||
    rows.length * indices.length > runLimit
  )
    throw Error('Choose a folder with requests, up to 50 rows at once and up to 10,000 requests in total.');
}

function destination(address: string) {
  const fault = 'A server address is missing or unsafe. Use HTTP or HTTPS and set the server before running.';
  // Parsing a URL alone can normalize a missing host or embedded credentials.
  if (!/^https?:\/\/[^/\\?\s#@{}]+(?:[/?#]|$)/i.test(address) || /[\\\r\n\t]/.test(address)) throw Error(fault);
  try {
    const url = new URL(address);
    if (!url.hostname || url.username || url.password || /[{}]/.test(url.host)) throw Error();
    return url.origin;
  } catch {
    throw Error(fault);
  }
}

export function reviewRun(project: ApiProject, environment: number, indices: number[], rows: Row[], secrets: Secrets) {
  limits(rows, indices, 1);
  const issue = projectProblem(project, secrets);
  if (issue) throw Error(issue);
  const env = project.environments[environment]!;
  const hosts = new Set<string>(),
    changes = new Set<string>();
  const slots = new Set(env.variables.filter((f) => f.kind === 'secret').map((f) => f.name.trim()));
  const signIns = basicSignIns(project);
  const reviewed = new Set<Row>();
  for (const record of rows) {
    if (reviewed.has(record)) continue;
    reviewed.add(record);
    const fields = new Map(Object.entries(record));
    for (const [name, value] of fields)
      if (!name || slots.has(name) || sensitive(name) || pastedField({ kind: 'plain', name, value }))
        throw Error('A table field may contain a secret. Remove that column and use a secret variable.');
    const scope = withCaptured(env, fields);
    const reader = readerOf(scope, secrets, signIns);
    const pending = new Set<string>();
    for (const index of indices) {
      const request = readyRequest(project, index);
      const prepared = prepare(request, scope, secrets, reader());
      if (prepared.missing.some((name) => !pending.has(name)))
        throw Error('A variable is missing. Set it in the chosen environment or add a matching column.');
      if (prepared.problems.length) throw Error(prepared.problems[0]);
      const origin = destination(prepared.preview.address);
      if (destination(prepared.request.address) !== origin)
        throw Error('The server uses a secret. Set a public server address and keep secrets in the request.');
      hosts.add(origin);
      if (env.protected && ['POST', 'PUT', 'PATCH', 'DELETE'].includes(request.method)) changes.add(request.method);
      for (const rule of project.checks?.[index] ?? [])
        if (rule.kind === 'capture') {
          if (!rule.value || slots.has(rule.value) || sensitive(rule.value))
            throw Error('A kept value needs a different name. Choose a name outside the secret variables.');
          // Captures are not known until execution. They may change a path or a
          // body, but cannot supply a destination or fall back to a stale value.
          pending.add(rule.value);
          scope.variables = scope.variables.filter((field) => field.name.trim() !== rule.value);
        }
    }
  }
  return { hosts: [...hosts].sort(), changes: [...changes] };
}

type Send = (request: ApiRequest, secrets: string[], preview: VisibleRequest) => Promise<Reply>;
type Settings = { stopOnFailure?: boolean; hosts?: string[]; stop?: () => void };
export async function runRows(
  project: ApiProject,
  environment: number,
  indices: number[],
  rows: Row[],
  secrets: Secrets,
  parallel: number,
  send: Send,
  stopped: () => boolean,
  progress?: (row: RunResult, reply: Reply | undefined, secrets: string[]) => void,
  options: Settings = {},
) {
  limits(rows, indices, parallel);
  const report: RunResult[] = [];
  let next = 0,
    halted = false;
  const signIns = basicSignIns(project);
  const done = () => halted || stopped();
  async function lane() {
    while (next < rows.length && !done()) {
      const row = next++;
      const scope = withCaptured(project.environments[environment]!, new Map(Object.entries(rows[row]!)));
      const reader = readerOf(scope, secrets, signIns);
      for (const index of indices) {
        if (done()) return;
        const request = readyRequest(project, index);
        const input = prepare(request, scope, secrets, reader());
        const rules = project.checks?.[index] ?? [];
        for (const rule of rules)
          if (rule.kind === 'capture')
            scope.variables = scope.variables.filter((field) => field.kind === 'secret' || field.name.trim() !== rule.value);
        const result: RunResult = { row, index, ok: false, status: 0, elapsed: 0, problem: '' };
        let reply: Reply | undefined;
        if (input.missing.length || input.problems.length) result.problem = 'Check fields and variables, then run again.';
        else
          try {
            if (options.hosts && !options.hosts.includes(destination(input.request.address)))
              result.problem = 'Server changed. Review the run again.';
            else {
              reply = await send(input.request, input.secrets, input.preview);
              result.status = reply.status;
              result.elapsed = reply.elapsed;
              const answer = await checkedReply(reply, rules, done);
              const { results, captured } = evaluate(answer, rules);
              const failed = results.findIndex((r) => !r.ok);
              const accepted = rules.some((r) => r.kind !== 'capture') || (reply.status >= 200 && reply.status < 300);
              result.ok = accepted && failed === -1;
              if (result.ok) scope.variables = withCaptured(scope, captured).variables;
              else if (answer.more && failed !== -1) result.problem = 'Use a JSON answer up to 2 MiB for field checks.';
              else
                result.problem =
                  failed === -1
                    ? 'Open the request and check its status.'
                    : 'Open the request and review check ' + (failed + 1) + '.';
            }
          } catch {
            result.problem = 'Request failed. Check the server and permissions, then try again.';
          }
        if (done()) {
          if (reply?.id) await releaseReply(reply);
          return;
        }
        report.push(result);
        progress?.(result, reply, input.secrets);
        if (!result.ok && options.stopOnFailure) {
          halted = true;
          options.stop?.();
          return;
        }
      }
    }
  }
  await Promise.all(Array.from({ length: Math.min(parallel, rows.length) }, lane));
  return report.sort((a, b) => a.row - b.row || a.index - b.index);
}

export async function releaseReply(reply: Reply) {
  if (reply.id) await call('apiStudio', { ask: { act: 'forget', id: reply.id } }).catch(() => {});
}
