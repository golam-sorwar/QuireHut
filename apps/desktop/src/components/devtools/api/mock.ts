import { reactive } from 'vue';
import type { ApiProject } from '@/bindings/ApiProject';
import type { ApiStudioAsk } from '@/bindings/ApiStudioAsk';
import { call, asError } from '@/lib/bridge';
import { explain } from '@/lib/format';
import type { ApiRequest } from '@/bindings/ApiRequest';
import type { MockRoute } from '@/bindings/MockRoute';
import { methods, unsafeRoute } from './request';
import { readJson } from '@/lib/exact_json';
import { MASKED_SECRET } from '@/lib/devtools';
import { coveredAnswer } from './cover';

type Activity = { method: string; route: string; status: number; explanation: string };
type Decision = (
  | { matched: number; conditions: number; step?: number }
  | {
      reason: 'method' | 'path' | 'condition';
    }
) & {
  firstMiss?: { route: number; condition: number; source: string } | null;
};
type Status = { port: number | null; activity: (Omit<Activity, 'explanation'> & { decision?: Decision })[] };
type Action = Extract<ApiStudioAsk, { act: 'start' | 'reset' | 'stop' | 'status' }>;

export const mock = reactive({ port: null as number | null, activity: [] as Activity[], busy: false, warning: '' });
let version = 0;

// Use the server's route order, not the open project's routes or the response status.
function explanation(decision?: Decision) {
  if (!decision) return '';
  const miss = decision.firstMiss;
  const skipped =
    miss &&
    Number.isInteger(miss.route) &&
    Number.isInteger(miss.condition) &&
    ['path', 'query', 'header', 'body'].includes(miss.source)
      ? `Route ${miss.route}: condition ${miss.condition} (${miss.source}) did not match.`
      : '';
  if ('reason' in decision) {
    if (decision.reason === 'method') return 'The path matched, but the method did not.';
    if (decision.reason === 'path') return 'No route matched the path.';
    return skipped;
  }
  const { matched, conditions } = decision;
  if (!Number.isInteger(matched) || !Number.isInteger(conditions)) return '';
  const why = conditions
    ? `the method, path and ${conditions === 1 ? 'its condition' : `all ${conditions} conditions`}.`
    : 'the method and path. No conditions.';
  const step = decision.step;
  const sequence = Number.isInteger(step) && step! > 0 ? ` Answer ${step} of the route's sequence.` : '';
  return `Route ${matched} matched ${why}` + (skipped ? ' ' + skipped : '') + sequence;
}

async function update(ask: Action) {
  if (mock.busy) return;
  const current = ++version;
  const changing = ask.act !== 'status';
  if (changing) {
    mock.busy = true;
    mock.warning = '';
  }
  try {
    const reply = (await call('apiStudio', { ask })) as Status;
    if (current !== version) return;
    mock.port = reply.port;
    mock.activity = reply.activity.slice(0, 200).map(({ method, route, status, decision }) => ({
      method,
      route,
      status,
      explanation: explanation(decision),
    }));
  } catch (error) {
    if (current === version) mock.warning = explain(asError(error)).title;
  } finally {
    if (changing) mock.busy = false;
  }
}
export function refresh() {
  return update({ act: 'status' });
}
export function start(project: ApiProject, port: number) {
  return update({ act: 'start', port, routes: project.routes, samples: project.samples });
}
export function reset() {
  return update({ act: 'reset' });
}
export function stop() {
  return update({ act: 'stop' });
}

type Reply = { status: number; body: string; binary?: boolean; more?: boolean; mime?: string };

/** Use the saved address template, never expanded variables or an actual response URL. */
export function routeFromAnswer(request: ApiRequest, reply: Reply, secrets: readonly string[] = []): MockRoute | null {
  if (
    reply.binary ||
    reply.more ||
    !methods.includes(request.method) ||
    !Number.isInteger(reply.status) ||
    reply.status < 200 ||
    reply.status > 599
  )
    return null;
  if (typeof reply.body !== 'string') return null;
  if (new TextEncoder().encode(reply.body).length > 1024 * 1024) return null;
  const [address = ''] = request.address.trim().split(/[?#]/, 1);
  let path = address.replace(/^https?:\/\/[^/]+/i, '').replace(/^\{\{[^{}]+\}\}(?=\/|$)/, '') || '/';
  path = path.replace(/\/\{\{\s*([\w.-]+)\s*\}\}(?=\/|$)/g, '/:$1');
  if (
    !address ||
    !path.startsWith('/') ||
    path.startsWith('//') ||
    path.length > 2048 ||
    /[\s\\]/.test(path) ||
    path.includes('{{')
  )
    return null;
  const mime = (reply.mime ?? '').split(';', 1)[0]?.trim().toLowerCase();
  const doc = readJson(reply.body);
  const body = coveredAnswer(reply.body, doc, secrets);
  if (body.includes(MASKED_SECRET) || body.includes('{{')) return null;
  const route: MockRoute = {
    method: request.method,
    path,
    status: reply.status,
    delay: 0,
    body,
    table: null,
    headers: [],
  };
  if (mime && /^(application\/(?:json|xml)|text\/(?:plain|csv|xml))$/.test(mime)) {
    route.headers.push({ kind: 'plain', name: 'Content-Type', value: mime });
  }
  return unsafeRoute(route) ? null : route;
}

/** Imported OpenAPI request paths include {{name}} parameters. Preserve each once in source order. */
export function routesFromRequests(requests: ApiRequest[]): MockRoute[] {
  const result: MockRoute[] = [];
  const seen = new Set<string>();
  for (const request of requests) {
    const route = routeFromAnswer(request, {
      status: request.method === 'POST' ? 201 : 200,
      body: '{"ok":true}',
      mime: 'application/json',
    });
    if (!route) continue;
    const key = route.method + ' ' + route.path;
    if (!seen.has(key)) {
      seen.add(key);
      result.push(route);
    }
  }
  return result;
}
