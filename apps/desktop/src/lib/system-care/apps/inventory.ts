import type { AppLocation } from '@/bindings/AppLocation';
import type { AppObservation } from '@/bindings/AppObservation';
import type { AppsInventory } from '@/bindings/AppsInventory';

type Change = 'Newly seen' | 'No longer seen' | 'Details changed' | 'Check coverage';
export interface Finding {
  id: number;
  name: string;
  source: AppLocation;
  entry: AppObservation;
  previous?: AppObservation;
  current: boolean;
  change: Change | null;
  matches: Finding[];
  repeated: boolean;
}
export type InventoryFilter = 'all' | AppLocation['kind'] | 'duplicates' | 'changes';
export type Scope = 'all' | 'account' | 'shared';

export const evidence = { app: 'App entry', startup: 'Startup', background: 'Background', data: 'Data match' };
export const coverage = { checked: 'Checked', limited: 'Limit reached', unavailable: 'Unavailable', missing: 'Location missing' };

export function scope(source: AppLocation) {
  return source.account ? 'This account' : 'On this computer';
}

function location(source: AppLocation) {
  return JSON.stringify([source.kind, source.account, source.label]);
}

function complete(source?: AppLocation) {
  return source?.state === 'checked' && !source.skipped;
}

// Data folders carry comparison tokens only, apart from the protected current app.
// A name observed before a change can explain a match that remains after the change.
export function compareInventory(now: AppsInventory, before: AppsInventory | null) {
  const labels = new Map<string, string>();
  for (const source of [...(before?.sources ?? []), ...now.sources]) {
    if (source.kind === 'data') continue;
    for (const entry of source.entries) if (entry.name) labels.set(entry.token, entry.name);
  }

  let serial = 0;
  function index(reading: AppsInventory | null, current: boolean) {
    const groups = new Map<string, Finding[]>();
    for (const source of reading?.sources ?? []) {
      for (const entry of source.entries) {
        const name = entry.name ?? labels.get(entry.token);
        if (!name) continue;
        const key = JSON.stringify([location(source), entry.token]);
        const group = groups.get(key) ?? [];
        group.push({ id: ++serial, source, entry, name, current, change: null, matches: [], repeated: false });
        groups.set(key, group);
      }
    }
    return groups;
  }

  const rows: Finding[] = [];
  const byName = new Map<string, Finding[]>();
  const earlier = index(before, false);
  const oldSources = new Map(before?.sources.map((s) => [location(s), s]));
  const sources = new Map(now.sources.map((s) => [location(s), s]));
  for (const [key, group] of index(now, true)) {
    const prior = earlier.get(key) ?? [];
    const unique = group.length === 1 && prior.length === 1;
    for (const row of group) {
      rows.push(row);
      const { source, entry } = row;
      const matches = byName.get(entry.token) ?? [];
      matches.push(row);
      byName.set(entry.token, matches);
      if (!before) continue;
      const exact = prior.findIndex(
        (r) =>
          r.entry.version === entry.version &&
          r.entry.modified === entry.modified &&
          r.entry.login === entry.login &&
          r.name === row.name,
      );
      if (exact >= 0) prior.splice(exact, 1);
      else if (!complete(source) || !complete(oldSources.get(location(source)))) row.change = 'Check coverage';
      else if (unique) {
        row.previous = prior.pop()?.entry;
        row.change = 'Details changed';
      } else row.change = 'Newly seen';
    }
  }
  for (const group of earlier.values()) {
    for (const row of group) {
      row.change = complete(row.source) && complete(sources.get(location(row.source))) ? 'No longer seen' : 'Check coverage';
      rows.push(row);
    }
  }
  // These are possible connections only. Never merge scopes or infer ownership from a name.
  for (const group of byName.values()) {
    const apps = group.filter((r) => r.source.kind === 'app');
    if (apps.length > 1) for (const row of apps) row.repeated = true;
  }
  for (const row of rows) row.matches = byName.get(row.entry.token) ?? [];
  return rows.sort((a, b) => a.name.localeCompare(b.name) || a.source.label.localeCompare(b.source.label));
}

export function matchingEntries(rows: Finding[], query: string, filter: InventoryFilter, area: Scope) {
  const text = query.trim().toLowerCase();
  return rows.filter(({ name, source, entry, current, repeated, change }) => {
    if (area !== 'all' && source.account !== (area === 'account')) return false;
    if (filter === 'changes') {
      if (!change) return false;
    } else {
      if (!current) return false;
      if (filter === 'duplicates') {
        if (!repeated) return false;
      } else if (filter !== 'all' && filter !== source.kind) return false;
    }
    return (
      !text ||
      [name, source.label, entry.version, entry.publisher, evidence[source.kind]].some((s) => s?.toLowerCase().includes(text))
    );
  });
}

/** A new entry is meaningful only if both readings covered the same location. */
export function startupFirst(rows: readonly Finding[]) {
  return [...rows].sort((a, b) => Number(b.change === 'Newly seen') - Number(a.change === 'Newly seen'));
}

export function canTryLogin(row: Finding) {
  return (
    row.current &&
    row.source.kind === 'startup' &&
    row.source.account &&
    complete(row.source) &&
    !row.source.label.startsWith('RunOnce') &&
    !!row.entry.name &&
    !!row.entry.token &&
    !row.entry.viewOnly &&
    !['disabled', 'hidden'].includes(row.entry.login ?? '') &&
    !/(?:backup|security|password|antivirus|firewall|keychain|sync|onedrive|dropbox|defender|quirehut|foliofern)/i.test(
      row.name,
    ) &&
    row.matches.filter((r) => r.source.kind === 'startup').length === 1
  );
}

export interface LoginTrial {
  name: string;
  source: string;
  token: string;
  modified: number | null;
  version: string | null;
  login?: string;
  baseline: number;
  at: number;
  reply?: 'missed' | 'fine';
}

export function startTrial(row: Finding, inventory: AppsInventory): LoginTrial | undefined {
  if (!canTryLogin(row) || !inventory.sources.includes(row.source)) return;
  return {
    name: row.name,
    source: row.source.label,
    token: row.entry.token,
    modified: row.entry.modified,
    version: row.entry.version,
    login: row.entry.login,
    baseline: inventory.observedAt,
    at: Date.now(),
  };
}

// The process-local token matches a name. Neither a name nor a registration
// establishes whether the operating system will actually launch the app.
export function trialEvidence(trial: LoginTrial, inventory: AppsInventory) {
  if (inventory.observedAt <= trial.baseline || inventory.observedAt < trial.at) return 'pending';
  const startup = inventory.sources.filter((s) => s.kind === 'startup');
  const same = startup.filter((s) => s.account && s.label === trial.source);
  const source = same[0];
  if (!source || same.length !== 1 || !complete(source)) return 'uncertain';
  const matches = startup.flatMap((s) => s.entries.filter((entry) => entry.token === trial.token));
  if (!matches.length) return 'absent';
  const entry = matches[0]!;
  if (matches.length !== 1 || !source.entries.includes(entry) || entry.name !== trial.name) return 'uncertain';
  if (entry.login === 'disabled' || entry.login === 'hidden') return 'disabled';
  if (entry.login === 'enabled') return 'enabled';
  if (entry.modified !== trial.modified || entry.version !== trial.version) return 'changed';
  return 'present';
}

export const trialNotes = {
  disabled: 'This registration is now marked off or hidden. Other ways to start may remain.',
  enabled: 'This registration is still marked on. Check the same entry in login settings.',
  pending: 'Check the entry again after changing your login settings.',
  uncertain: 'The original entry could not be matched reliably. Check your login settings.',
  absent: 'No matching registration in the original location. Other ways to start may remain.',
  changed: 'The registration changed. Check whether an update affected your login settings.',
  present: 'The registration is still listed. It can remain listed even when disabled.',
};

export function nextStep(row: Finding, platform?: string) {
  const { source, current, entry } = row;
  if (!current)
    return 'This entry was visible earlier. Check for an update, a moved installation or an unavailable location. Recheck before making changes.';
  if (source.kind === 'data') {
    return entry.name === 'QuireHut'
      ? 'QuireHut may still use settings and recovery copies under its previous name, FolioFern Studio. Keep them.'
      : 'Only the folder name matched a current or earlier label. Keep it until the app owner confirms its use. It may contain drafts, settings or shared work.';
  }
  if (source.kind === 'background') {
    return 'This is a background registration. Its owner, trigger and running state are unknown. Check the app’s sync, notification and update preferences. Leave services, drivers and managed helpers with their owner.';
  }
  if (source.kind === 'startup') {
    if (platform === 'macos')
      return 'Check Login Items and background activity in System Settings. An agent may respond to events independently of a login choice.';
    if (platform === 'windows')
      return source.label.startsWith('RunOnce')
        ? 'This registration requests a one-time start. Check for a pending setup or update with the installer before changing anything.'
        : 'Check Startup apps in Windows Settings for the same entry. A registration can remain when startup is disabled.';
    return 'Check your desktop’s autostart settings. A personal override can hide a shared entry. Removing the override can expose the shared entry again.';
  }
  if (source.label === 'System applications' || source.label === 'Utilities')
    return 'Leave system apps in place. Check the system’s default apps and notification settings for a smaller change.';
  if (platform === 'macos')
    return 'This is an app bundle. Confirm the exact copy and version in Finder. Check the installer or store for its supported removal steps.';
  if (platform === 'windows')
    return 'Compare the registration, version and account in Installed apps. Ask the installer about repair before considering reset or removal.';
  if (source.label === 'Flatpak')
    return 'Check the same account or system installation in Flatpak. Review shared runtimes and retained data separately.';
  return 'A launcher may be a shortcut to a different copy. Check its owner in your software manager and review every proposed package change.';
}
