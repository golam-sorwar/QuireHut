import { reactive } from 'vue';
import type { ApiProject } from '@/bindings/ApiProject';
import type { ApiStudioAsk } from '@/bindings/ApiStudioAsk';
import { call, asError } from '@/lib/bridge';
import { explain } from '@/lib/format';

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
