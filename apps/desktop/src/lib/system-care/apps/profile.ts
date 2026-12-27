import type { Finding } from './inventory';
import { connections } from './insights';

export type AppView = 'all' | 'large' | 'login' | 'older' | 'publisher';
const large = 100 * 1024 * 1024;
const quarter = 90 * 86_400_000;

export function appView(rows: Finding[], view: AppView, at: number, loginNames: ReadonlySet<number>) {
  switch (view) {
    case 'all':
      return rows;
    case 'large':
      return rows.filter((r) => (r.entry.sizeBytes ?? 0) >= large).sort((a, b) => b.entry.sizeBytes! - a.entry.sizeBytes!);
    case 'login':
      return rows.filter((r) => loginNames.has(r.id));
    case 'older':
      return rows
        .filter((r) => r.entry.lastOpened && at - r.entry.lastOpened >= quarter)
        .sort((a, b) => a.entry.lastOpened! - b.entry.lastOpened!);
    case 'publisher':
      return rows.filter((r) => r.entry.publisher).sort((a, b) => a.entry.publisher!.localeCompare(b.entry.publisher!));
  }
}

export function remainingData(rows: Finding[]) {
  // A disappeared application registration is evidence for review only. Never infer uninstall or authorise cleanup.
  const gone = new Set(rows.filter((r) => r.source.kind === 'app' && r.change === 'No longer seen').map((r) => r.entry.token));
  for (const row of rows) if (row.current && row.source.kind === 'app') gone.delete(row.entry.token);
  return new Set(rows.filter((r) => r.source.kind === 'data' && r.current && gone.has(r.entry.token)).map((r) => r.id));
}

export function startupAdvice(source: string) {
  if (source.startsWith('RunOnce'))
    return {
      why: 'Requests a one-time launch after sign-in.',
      impact: 'Turning this off may interrupt a pending update or installation.',
    };
  if (source.includes('timer'))
    return {
      why: 'A timer can request work on a schedule.',
      impact: 'Changing it can delay backups, sync or updates.',
    };
  if (source === 'Launch agents')
    return {
      why: 'An agent can open at login or when an event occurs.',
      impact: 'Changing it can stop notifications, sync or updates for this account.',
    };
  if (source === 'Launch daemons' || source === 'Services and drivers' || source.includes('services'))
    return {
      why: 'This entry can provide a service to other apps or the system.',
      impact: 'Disabling a service can affect shared features or devices. Leave changes to its owner.',
    };
  return {
    why: 'This entry can ask your desktop to start an app when you sign in.',
    impact: 'If disabled, the app may need to be opened manually for notifications or sync.',
  };
}

export function returnClues(row: Finding, rows: Finding[]) {
  const links = connections(row, rows).map((link) => link.other);
  const clues: string[] = [];
  if (row.repeated || links.filter((item) => item.source.kind === 'app').length > 1)
    clues.push('Several app entries share a label. Check each installation and account.');
  if (row.previous?.version && row.entry.version && row.previous.version !== row.entry.version)
    clues.push('The version changed between readings. An update may have changed the startup settings.');
  if (links.some((item) => item.source.kind === 'startup' && item.change === 'Newly seen'))
    clues.push('A related startup name appeared in the same check.');
  else if (links.some((item) => item.source.kind === 'startup'))
    clues.push('A similar name appears in the login list. Check whether it is enabled.');
  if (links.some((item) => item.source.kind === 'background'))
    clues.push('A background entry with a related name was visible at the same time.');
  if (!clues.length)
    clues.push('These readings do not explain why it opened. Check whether the desktop restored your last session.');
  return clues;
}
