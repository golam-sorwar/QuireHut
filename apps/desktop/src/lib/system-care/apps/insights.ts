import type { CareActivity } from '@/bindings/CareActivity';
import type { Finding } from './inventory';

const executable = (name: string) => name.toLowerCase().replace(/\.(exe|app|desktop|lnk)$/, '');
const changeTypes = ['Newly seen', 'Details changed', 'No longer seen', 'Check coverage'] as const;
export type Difference = (typeof changeTypes)[number];

export function differences(rows: Finding[]) {
  return changeTypes
    .map((name) => ({ name, count: rows.filter((row) => row.change === name).length }))
    .filter((group) => group.count);
}

// A service label, executable and app name can belong to unrelated products. Never use a comparison to authorise an action.
export function observed(row: Finding, sample: CareActivity | null) {
  if (!row.current || !sample || row.source.kind === 'data') return [];
  const label = executable(row.name);
  return label ? sample.entries.filter((entry) => executable(entry.name) === label) : [];
}

export function matchingProcesses(rows: Finding[], sample: CareActivity | null) {
  if (!sample) return [];
  const names = new Set(sample.entries.map((entry) => executable(entry.name)).filter(Boolean));
  return rows.filter((row) => row.current && row.source.kind !== 'data' && names.has(executable(row.name)));
}

function parentLabel(name: string) {
  const clean = executable(name);
  const stem = clean.replace(/(?:[. _-]+(?:helper|agent|updater|launcher|service|daemon|autostart))+$/, '');
  // A short prefix or a generic word gives too many false connections.
  return stem.length >= 4 && stem !== clean ? stem : null;
}

export function loginMatches(rows: Finding[]) {
  const exact = new Set<string>();
  const possible = new Set<string>();
  for (const row of rows) {
    if (!row.current || row.source.kind !== 'startup') continue;
    exact.add(row.entry.token);
    const stem = parentLabel(row.name);
    if (stem) possible.add(stem);
  }
  return new Set(
    rows
      .filter(
        (row) => row.current && row.source.kind === 'app' && (exact.has(row.entry.token) || possible.has(executable(row.name))),
      )
      .map((row) => row.id),
  );
}

export function connections(row: Finding, rows: Finding[]) {
  const exact = row.matches.filter((r) => r !== row).map((other) => ({ other, reason: 'Same name' }));
  if (row.source.kind === 'data') return exact;
  const app = row.source.kind === 'app';
  const base = app ? executable(row.name) : parentLabel(row.name);
  if (!base) return exact;
  const related = rows.filter((r) => {
    if (!r.current || r.entry.token === row.entry.token || !r.entry.name || r.source.kind === 'data') return false;
    return app ? r.source.kind !== 'app' && parentLabel(r.name) === base : r.source.kind === 'app' && executable(r.name) === base;
  });
  return [...exact, ...related.map((other) => ({ other, reason: 'Similar label' }))];
}

export function tip(row: Finding, active: boolean, platform?: string) {
  if (row.change === 'Check coverage') return 'Check the source gaps before deciding what changed.';
  if (!row.current) return 'Check for an update or a moved app before treating this as removed.';
  if (row.source.kind === 'data') return 'Keep these files. Name matches can include settings or personal work.';
  if (row.repeated) return 'Compare each installation and its account before removing anything.';
  if (active) return 'Check the matching process. Save work and let any sync or calls finish first.';
  if (row.source.kind === 'background') return 'Check who needs this helper before changing its settings.';
  if (row.source.kind === 'startup') {
    if (row.source.label.startsWith('RunOnce')) return 'Check for a pending setup. This entry can request a one-time launch.';
    return 'Check whether this entry is enabled. A restored session can reopen an app too.';
  }
  if (['System applications', 'Utilities'].includes(row.source.label))
    return 'Keep system apps in place. Check notification and default app settings instead.';
  if (platform === 'linux' && row.source.label !== 'Flatpak')
    return 'Check the software manager. A launcher may only be a shortcut.';
  if (!row.source.account) return 'Check with other users first. This entry applies to the whole computer.';
  return 'Check for unfinished work and keep a way to reinstall.';
}

export const comparisonLimit = 8;

// A review is bound to this inventory's row IDs. Equal labels can describe different accounts and versions.
export function compareApps(rows: Finding[], chosen: readonly number[]) {
  const applications = rows.filter((row) => row.current && row.source.kind === 'app' && row.entry.name);
  const selectedIds = new Set(chosen.slice(0, comparisonLimit));
  const selected = applications.filter((app) => selectedIds.has(app.id));
  type Group = { total: number; chosen: number; personal: number };
  const labels = new Map<string, Group>();
  const tokens = new Map<string, Group>();
  for (const app of applications) {
    for (const [groups, name] of [
      [labels, executable(app.name)],
      [tokens, app.entry.token],
    ] as const) {
      const bucket = groups.get(name) ?? { total: 0, chosen: 0, personal: 0 };
      bucket.total++;
      if (selectedIds.has(app.id)) bucket.chosen++;
      if (app.source.account) bucket.personal++;
      groups.set(name, bucket);
    }
  }

  const links: { row: Finding; candidates: number; outside: number; mixedScope: boolean }[] = [];
  for (const row of rows) {
    if (!selected.length) break;
    if (!row.current || row.source.kind === 'app') continue;
    const label = row.source.kind === 'data' ? null : parentLabel(row.name);
    const exact = tokens.get(row.entry.token);
    // Removing a helper suffix always gives a different name. Data folders match by opaque token only.
    const similar = label ? labels.get(label) : undefined;
    const included = (exact?.chosen ?? 0) + (similar?.chosen ?? 0);
    if (!included) continue;
    const candidates = (exact?.total ?? 0) + (similar?.total ?? 0);
    const personal = (exact?.personal ?? 0) + (similar?.personal ?? 0);
    const mixedScope = row.source.account ? personal < candidates : personal > 0;
    links.push({ row, candidates, outside: candidates - included, mixedScope });
  }

  return {
    selected,
    links: links.sort((a, b) => b.candidates - a.candidates || Number(b.mixedScope) - Number(a.mixedScope)),
    shared: links.filter((match) => match.candidates > 1).length,
    outside: links.filter((match) => match.outside > 0).length,
    repeated: selected.filter((row) => row.repeated).length,
    computerWide: selected.filter((row) => !row.source.account).length,
  };
}
