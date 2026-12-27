import { reactive } from 'vue';
import type { ApiProject } from '@/bindings/ApiProject';
import type { ApiStudioAsk } from '@/bindings/ApiStudioAsk';
import { call, asError } from '@/lib/bridge';
import { explain } from '@/lib/format';
import type { ApiRequest } from '@/bindings/ApiRequest';
import type { MockRoute } from '@/bindings/MockRoute';
import { methods, unsafeRoute } from './request';

type Activity = { method: string; route: string; status: number };
type Status = { port: number | null; activity: Activity[] };
type Action = Extract<ApiStudioAsk, { act: 'start' | 'reset' | 'stop' | 'status' }>;

export const mock = reactive({ port: null as number | null, activity: [] as Activity[], busy: false, warning: '' });
let version = 0;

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
    // Keep only route templates and status, never request values.
    mock.activity = reply.activity.slice(0, 200).map(({ method, route, status }) => ({ method, route, status }));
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
export function routeFromAnswer(request: ApiRequest, reply: Reply): MockRoute | null {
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
  let path = address.replace(/^https?:\/\/[^/]+/i, '').replace(/^\{\{\s*[^{}]+?\s*\}\}(?=\/|$)/, '') || '/';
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
  const route: MockRoute = {
    method: request.method,
    path,
    status: reply.status,
    delay: 0,
    body: reply.body,
    table: null,
    headers: [],
  };
  if (mime && /^(application\/(?:[\w.+-]+\+)?(?:json|xml)|text\/(?:plain|csv|xml))$/.test(mime)) {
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
