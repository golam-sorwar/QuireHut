import type { ApiCheck } from '@/bindings/ApiCheck';
import type { ApiField } from '@/bindings/ApiField';
import type { ApiEnvironment } from '@/bindings/ApiEnvironment';
import type { ApiProject } from '@/bindings/ApiProject';
import type { ApiRequest } from '@/bindings/ApiRequest';
import { call } from '@/lib/bridge';
import { isSecretEnvValue, MASKED_SECRET } from '@/lib/devtools';
import { compactJson } from '@/lib/exact_json';
import { limit, parse } from '@/lib/studio/document';
import { validateSchema } from '@/lib/studio/schema';
import { pasted } from './credentials';
import { fieldSteps } from './path';
import { pastedField, sensitive } from './request';
import { atPath } from './response';
import { holdsSecret } from './spelling';
import { asWritten } from './variables';

export interface Reply {
  status: number;
  bytes: number;
  elapsed: number;
  headers: [string, string][];
  body: string;
  connect?: number;
  wait?: number;
  receive?: number;
  id?: string;
  mime?: string;
  redirects?: string[];
  binary?: boolean;
  more?: boolean;
  next?: number;
}

// A credential can be removed or changed while its answer is still open.
// Keep its spellings only as long as the associated answer, never in the reply data.
export const answerSecrets = new WeakMap<Reply, readonly string[]>();

export const kinds = {
  status: 'Status is',
  time: 'Time in ms is at most',
  header: 'Header equals',
  exists: 'Field exists',
  equals: 'Field equals',
  contains: 'Field contains',
  kind: 'Field type is',
  count: 'Item count is',
  schema: 'Fits JSON schema',
  capture: 'Use this value later',
};

/** The checks of a request, to add to. They belong to the request itself, so they go wherever it goes. */
export function checksOf(request: ApiRequest) {
  // The value of `??=` is the bare new list, and nothing notices what is put into that. Read it back through the request.
  request.checks ??= [];
  return request.checks;
}

/** Checks of an older project that belong to no request. They stay in the file until a person decides. */
export const strayChecks = (project: ApiProject) => (project.checks ?? []).flat();
export function strayWords(project: ApiProject) {
  const count = strayChecks(project).length;
  return count ? `${count} ${count === 1 ? 'check belongs' : 'checks belong'} to no request` : '';
}

export function readReply(response: Reply) {
  if (response.more || response.binary) return null;
  try {
    return parse(response.body);
  } catch {
    return null;
  }
}

const needsBody = (check: ApiCheck) => !['status', 'time', 'header'].includes(check.kind);

/** Only ordinary scalar values can become saved checks or appear in diagnostics. */
export function fieldCheck(doc: ReturnType<typeof readReply>, field: string, secrets: readonly string[]): ApiCheck | undefined {
  if (!doc || doc.repeated.length || field.length > 4096) return;
  const node = atPath(doc.root, field);
  if (!node || node.kind === 'object' || node.kind === 'array') return;
  const value = node.kind === 'string' ? node.value : compactJson(node);
  if (!publicCheck(field, value, secrets)) return;
  return { kind: 'equals', field, value };
}

export function publicCheck(field: string, value: string, secrets: readonly string[]) {
  const safe = (text: string) =>
    text.length <= 4096 &&
    !text.includes(MASKED_SECRET) &&
    !pasted(text) &&
    !isSecretEnvValue(text) &&
    !holdsSecret(text, secrets);
  return safe(value) && safe(field) && fieldSteps(field).every((step) => !sensitive(step) && safe(step));
}

// Only assemble JSON when a saved check needs it.
export async function checkedReply(reply: Reply, checks: ApiCheck[], stopped = () => false): Promise<Reply> {
  return checks.some(needsBody) ? wholeReply(reply, stopped) : reply;
}

/** The whole text of an answer that came in parts. Never accept a syntactically
 * valid prefix as the entire document, even when a page ends after a number. */
export async function wholeReply(reply: Reply, stopped = () => false): Promise<Reply> {
  if (!reply.id || !reply.more || reply.binary || reply.bytes > limit) return reply;
  let { body, next } = reply;
  let more: boolean = reply.more;
  while (more) {
    if (stopped() || !next || next > limit) return reply;
    const page = (await call('apiStudio', { ask: { act: 'answer', id: reply.id, offset: next, limit: 262144 } })) as Reply;
    if (page.binary || page.next === undefined || page.next <= next || body.length + page.body.length > limit) return reply;
    body += page.body;
    next = page.next;
    more = !!page.more;
  }
  const whole = { ...reply, body, next, more };
  const known = answerSecrets.get(reply);
  if (known) answerSecrets.set(whole, known);
  return whole;
}

export function evaluate(response: Reply, checks: ApiCheck[], doc = checks.some(needsBody) ? readReply(response) : null) {
  const captured = new Map<string, string>();
  const root = doc && !doc.repeated.length ? doc.root : undefined;
  const results = checks.map(({ kind, field, value }, i) => {
    const node = root && atPath(root, field);
    const text = () => (node?.kind === 'string' ? node.value : node && compactJson(node));
    const number = /^\d+$/.test(value) && Number.isSafeInteger(Number(value)) ? Number(value) : NaN;
    function passes() {
      switch (kind) {
        case 'status':
          return response.status === number;
        case 'time':
          return response.elapsed <= number;
        case 'header':
          return response.headers.some(([k, v]) => k.toLowerCase() === field.trim().toLowerCase() && v === value);
        case 'exists':
          return !!node;
        case 'equals':
          return text() === value;
        case 'contains':
          return !!value && !!text()?.includes(value);
        case 'kind':
          return node?.kind === value;
        case 'count':
          return node?.kind === 'array' && node.items.length === number;
        case 'schema':
          try {
            return !!node && !validateSchema(node, value).length;
          } catch {
            return false;
          }
        case 'capture': {
          // Captures are transient, ordinary scalars. Never turn a credential,
          // a masked placeholder or an object into a later request parameter.
          if (!node || !['string', 'number', 'boolean'].includes(node.kind)) return false;
          const scalar = text();
          if (
            !scalar ||
            scalar.length > 4096 ||
            scalar.includes(MASKED_SECRET) ||
            /^(?:\*+|\[redacted\])$/i.test(scalar) ||
            !/^[\w.-]{1,128}$/.test(value) ||
            sensitive(value) ||
            fieldSteps(field).some(sensitive) ||
            holdsSecret(scalar, answerSecrets.get(response) ?? []) ||
            isSecretEnvValue(scalar) ||
            pastedField({ kind: 'plain', name: value, value: scalar })
          )
            return false;
          captured.set(value, scalar);
          return true;
        }
        default:
          return false;
      }
    }
    const ok = passes();
    const label = Object.hasOwn(kinds, kind) ? kinds[kind as keyof typeof kinds] : 'Unknown check';
    const reason =
      !ok && needsBody({ kind, field, value }) && (response.more || response.binary)
        ? ' · Choose a complete JSON answer up to 2 MiB.'
        : '';
    return {
      ok,
      label:
        i +
        1 +
        ' · ' +
        label +
        (Number.isFinite(number) && ['status', 'count', 'time'].includes(kind) ? ' ' + value : '') +
        reason,
    };
  });
  return { results, captured };
}

export function withCaptured(env: ApiEnvironment, captured: Map<string, string>): ApiEnvironment {
  const fields = new Map(env.variables.map((v) => [v.name.trim(), v]));
  for (const [name, value] of captured)
    if (fields.get(name)?.kind !== 'secret' && !sensitive(name)) {
      const field: ApiField = { kind: 'plain', name, value };
      asWritten.add(field);
      fields.set(name, field);
    }
  return { ...env, variables: [...fields.values()] };
}
