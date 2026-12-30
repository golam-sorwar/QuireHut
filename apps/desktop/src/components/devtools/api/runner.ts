import { call } from '@/lib/bridge';
import type { ApiProject } from '@/bindings/ApiProject';
import type { ApiRequest } from '@/bindings/ApiRequest';
import { answerSecrets, checkedReply, evaluate, publicCheck, withCaptured, type Reply } from './checks';
import { sendApi } from './dispatch';
import { interrupted, type Outcome } from './outcome';
import {
  pastedField,
  prepare,
  readyRequest,
  projectProblem,
  requestInputs,
  sensitive,
  usedVariables,
  type Secrets,
  type VisibleRequest,
} from './request';
import { basicSignIns, places, readerOf, secretForms } from './variables';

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
  /** Physical sheet row when the run came from a selection. The batch position above still identifies retries. */
  sourceRow?: number;
  index: number;
  outcome?: Outcome;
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

const chainNames = new Set(['chain.uuid', 'chain.timestamp']);
type Chains = Map<number, Row>;

/** Inspect the chosen order without showing values or sending a request. The run still needs full review. */
export function dependencies(
  project: ApiProject,
  environment: number,
  indices: number[],
  secrets: Secrets,
  columns?: string[],
  {
    fresh,
    skipped,
    rows,
    conditions,
  }: {
    fresh?: boolean;
    skipped?: Map<number, number>;
    rows?: number;
    conditions?: ReadonlyMap<number, StepCondition>;
  } = {},
) {
  const variables = new Map(project.environments[environment]!.variables.map((field) => [field.name.trim(), field]));
  const known = secretForms(project.environments, secrets, basicSignIns(project));
  const slots = new Set(
    [...project.requests, ...(project.groups ?? [])].flatMap(({ signIn }) =>
      signIn && signIn.kind !== 'none' ? [signIn.slot.trim()] : [],
    ),
  );
  const visible = (name: string) =>
    !slots.has(name) && variables.get(name)?.kind !== 'secret' && /^[\w.-]{1,128}$/.test(name) && publicCheck(name, '', known);
  const label = (name: string) => (visible(name) ? name : 'Hidden name');
  const omitted = (index: number) => !!rows && skipped?.get(index) === rows;
  const nested = new Map<string, string[]>();
  const table = new Set(columns);
  const first = new Map<string, number>(),
    prior = new Map<string, number>();
  const outputs = indices.map((index) =>
    (project.checks?.[index] ?? [])
      .filter((c) => c.kind === 'capture')
      .map(({ field, value }) => {
        if (!visible(value) || !publicCheck(field, '', known) || (fresh && chainNames.has(value))) return;
        if (!first.has(value)) first.set(value, index);
        return value;
      }),
  );
  return indices.map((index, position) => {
    const request = readyRequest(project, index);
    const wanted = conditions?.get(index);
    // Only an earlier step of the same order can decide a later one.
    const gate =
      wanted && indices.indexOf(wanted.after) < position
        ? `Runs only if request ${wanted.after + 1} returns ${wanted.equals}`
        : undefined;
    const { sign, headers, form } = requestInputs(request);
    const needs: string[] = [];
    const visited = new Set<string>(),
      path = new Set<string>();
    function visit(name: string) {
      if (needs.length > 100) return;
      if (needs.length === 100) {
        needs.push('More inputs not shown');
        return;
      }
      if (path.has(name)) {
        needs.push(`${label(name)} · circular reference`);
        return;
      }
      if (visited.has(name)) return;
      visited.add(name);
      const field = variables.get(name);
      if (field?.kind === 'secret') {
        needs.push(secrets.get(field) ? 'Secret · set' : 'Secret · missing');
        return;
      }
      const from = prior.get(name),
        later = first.get(name);
      let source: string;
      if (fresh && chainNames.has(name)) source = field || table.has(name) ? 'name already in use' : 'generated per row';
      else if (from !== undefined && omitted(from)) source = `missing because request ${from + 1} is skipped`;
      else if (from !== undefined && skipped?.has(from)) source = `request ${from + 1} · missing on skipped rows`;
      else if (from !== undefined) source = `request ${from + 1}`;
      else if (table.has(name)) source = 'table column';
      else if (field?.value) source = 'environment';
      else if (!columns) source = 'check table at review';
      else if (later === index) source = 'missing before this request';
      else if (later !== undefined) source = `not available until request ${later + 1}`;
      else source = 'missing';
      needs.push(`${label(name)} · ${source}`);
      if (source === 'environment' && field) {
        if (!nested.has(name)) nested.set(name, [...new Set(places(field.value).map((part) => part.name))].slice(0, 101));
        path.add(name);
        for (const part of nested.get(name)!) visit(part);
        path.delete(name);
      }
    }
    for (const name of usedVariables({ ...request, headers, fields: form, signIn: undefined })) visit(name);
    if (sign) {
      const slot = variables.get(sign.slot.trim());
      needs.push(slot?.kind === 'secret' && secrets.get(slot) ? 'Sign-in secret · set' : 'Sign-in secret · missing');
    } else if (request.signIn && request.signIn.kind !== 'none') needs.push('Sign-in · check session');
    for (const field of [...headers, ...request.query, ...(form ?? [])])
      if (field.kind === 'secret') needs.push(secrets.get(field) ? 'Secret field · set' : 'Secret field · missing');
    const gives = outputs[position]!.map((name, i) => {
      if (!name) return `Check capture ${i + 1}`;
      const replaces = prior.has(name) || table.has(name) || variables.has(name);
      prior.set(name, index);
      return name + (replaces ? ' · replaces an earlier value' : '');
    });
    return { index, needs, gives: omitted(index) ? [] : gives, skipped: skipped?.get(index), gate };
  });
}

export function reviewRun(
  project: ApiProject,
  environment: number,
  indices: number[],
  rows: Row[],
  secrets: Secrets,
  fresh = false,
) {
  limits(rows, indices, 1);
  const issue = projectProblem(project, secrets);
  if (issue) throw Error(issue);
  const env = project.environments[environment]!;
  const conflict = 'Choose a different name for existing variables, columns or captures, or turn off fresh values.';
  if (fresh && env.variables.some((field) => chainNames.has(field.name.trim()))) throw Error(conflict);
  const hosts = new Set<string>(),
    changes = new Set<string>();
  const slots = new Set(env.variables.filter((f) => f.kind === 'secret').map((f) => f.name.trim()));
  const signIns = basicSignIns(project);
  const reviewed = new Set<Row>();
  for (const record of rows) {
    if (reviewed.has(record)) continue;
    reviewed.add(record);
    const fields = new Map(Object.entries(record));
    if (fresh && [...chainNames].some((name) => fields.has(name))) throw Error(conflict);
    for (const [name, value] of fields)
      if (!name || slots.has(name) || sensitive(name) || pastedField({ kind: 'plain', name, value }))
        throw Error('A table field may contain a secret. Remove that column and use a secret variable.');
    const scope = withCaptured(env, fields);
    const reader = readerOf(scope, secrets, signIns);
    // Leave generated names unresolved during review so they can never supply a server.
    const pending = new Set<string>(fresh ? chainNames : []);
    for (const index of indices) {
      const request = readyRequest(project, index);
      if (fresh && request.signIn && chainNames.has(request.signIn.slot.trim())) throw Error(conflict);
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
          if (fresh && chainNames.has(rule.value)) throw Error(conflict);
          if (!rule.value || slots.has(rule.value) || sensitive(rule.value))
            throw Error('A kept value needs a different name. Choose a name outside the secret variables.');
          // Captures are not known until execution. They may change a path or a
          // body, but cannot supply a destination or fall back to a stale value.
          pending.add(rule.value);
          scope.variables = scope.variables.filter((field) => field.name.trim() !== rule.value);
        }
    }
  }
  return { hosts: [...hosts].sort(), changes: [...changes], chains: fresh ? new Map<number, Row>() : undefined };
}

type Send = (request: ApiRequest, secrets: string[], preview: VisibleRequest, index: number) => Promise<Reply>;
/** Run a step only when an earlier step of the same row answered with a chosen status. */
export type StepCondition = { after: number; equals: number };
/** Repeat the same prepared request at a fixed interval until its status matches, with a capped number of tries. */
export type StepWait = { tries: number; every: number; status: number };
type Settings = {
  stopOnFailure?: boolean;
  hosts?: string[];
  stop?: () => void;
  skip?: ReadonlySet<string>;
  chains?: Chains;
  conditions?: ReadonlyMap<number, StepCondition>;
  waits?: ReadonlyMap<number, StepWait>;
};
export const waitTries = 20,
  waitInterval = 5000,
  waitTotal = 60000;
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
  for (const wait of options.waits?.values() ?? [])
    if (
      !Number.isInteger(wait.tries) ||
      wait.tries < 1 ||
      wait.tries > waitTries ||
      !Number.isInteger(wait.every) ||
      wait.every < 10 ||
      wait.every > waitInterval ||
      wait.tries * wait.every > waitTotal
    )
      throw Error('Choose a wait of 1 to 20 tries, 10 to 5000 ms apart, and up to a minute in total.');
  for (const condition of options.conditions?.values() ?? [])
    if (!Number.isInteger(condition.equals) || condition.equals < 100 || condition.equals > 599)
      throw Error('Choose a status from 100 to 599 for a condition.');
  const report: RunResult[] = [];
  let next = 0,
    halted = false;
  const signIns = basicSignIns(project);
  const done = () => halted || stopped();
  async function lane() {
    while (next < rows.length && !done()) {
      const row = next++;
      // Repeats can share the same table record. Only the batch position survives a reviewed replay.
      const { chains } = options;
      if (chains && !chains.has(row))
        chains.set(row, { 'chain.uuid': crypto.randomUUID(), 'chain.timestamp': String(Math.floor(Date.now() / 1000)) });
      const fields = new Map(Object.entries(rows[row]!));
      if (chains) for (const [name, value] of Object.entries(chains.get(row)!)) fields.set(name, value);
      const scope = withCaptured(project.environments[environment]!, fields);
      const reader = readerOf(scope, secrets, signIns);
      // The statuses of this row's earlier steps decide the simple conditions of its later steps.
      const statuses = new Map<number, number>();
      for (const index of indices) {
        if (done()) return;
        const gate = options.conditions?.get(index);
        if (gate) {
          const seen = statuses.get(gate.after);
          if (seen !== gate.equals) {
            const skipped: RunResult = {
              row,
              index,
              ok: true,
              status: 0,
              elapsed: 0,
              outcome: 'notSent',
              problem:
                seen === undefined
                  ? `Skipped: request ${gate.after + 1} did not run before this step.`
                  : `Skipped: request ${gate.after + 1} returned ${seen}, not ${gate.equals}.`,
            };
            report.push(skipped);
            progress?.(skipped, undefined, []);
            if (done()) return;
            continue;
          }
        }
        const request = readyRequest(project, index);
        const skip = options.skip?.has(row + ':' + index);
        const input = skip ? undefined : prepare(request, scope, secrets, reader());
        const rules = project.checks?.[index] ?? [];
        for (const rule of rules)
          if (rule.kind === 'capture')
            scope.variables = scope.variables.filter((field) => field.kind === 'secret' || field.name.trim() !== rule.value);
        // A skipped capture cannot supply a stale value from the environment or the table.
        if (!input) continue;
        const result: RunResult = { row, index, ok: false, status: 0, elapsed: 0, problem: '', outcome: 'notSent' };
        const wait = options.waits?.get(index);
        let reply: Reply | undefined;
        // A wait repeats the same prepared request at a fixed interval. Only the last answer is reported.
        for (let attempt = 0; ; attempt++) {
          reply = undefined;
          result.ok = false;
          result.status = 0;
          result.elapsed = 0;
          result.problem = '';
          result.outcome = 'notSent';
          const started = performance.now();
          if (input.missing.length || input.problems.length) {
            result.problem = 'Check fields and variables, then run again.';
            break;
          } else
            try {
              if (options.hosts && !options.hosts.includes(destination(input.request.address)))
                result.problem = 'Server changed. Review the run again.';
              else {
                result.outcome = 'noAnswer';
                reply = await send(input.request, input.secrets, input.preview, index);
                result.outcome = 'answered';
                result.status = reply.status;
                result.elapsed = reply.elapsed;
                answerSecrets.set(reply, input.secrets);
                const answer = await checkedReply(reply, rules, done);
                answerSecrets.set(answer, input.secrets);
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
            } catch (error) {
              if (!reply && result.outcome !== 'notSent') {
                const receipt = interrupted(request.method, error);
                result.outcome = receipt.outcome;
                result.status = receipt.status ?? 0;
                result.elapsed = Math.round(performance.now() - started);
              }
              if (reply || result.outcome === 'incomplete') {
                result.outcome = 'incomplete';
                result.problem = 'The server answered, but the body could not be checked.';
              } else {
                result.problem =
                  result.outcome === 'uncertain'
                    ? 'Check the server before repeating this change.'
                    : done()
                      ? 'Cancelled'
                      : 'Check the server and permissions.';
              }
            }
          if (!wait || result.outcome !== 'answered' || result.status === wait.status || attempt >= wait.tries || done()) break;
          // The answer of a try that will be repeated is not a result and not a kept receipt.
          if (reply?.id) await releaseReply(reply);
          await new Promise((wake) => setTimeout(wake, wait.every));
        }
        if (result.status) statuses.set(index, result.status);
        // Cancellation stops the next step, never the receipt for an attempt already started.
        report.push(result);
        progress?.(result, reply, input.secrets);
        if (!progress && reply?.id) await releaseReply(reply);
        if (done()) return;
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
