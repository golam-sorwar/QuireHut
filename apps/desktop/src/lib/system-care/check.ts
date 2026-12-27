import type { CarePlan } from '@/bindings/CarePlan';
import type { CareItem } from '@/bindings/CareItem';
import type { CareRecovery } from '@/bindings/CareRecovery';
import type { CareActivity } from '@/bindings/CareActivity';
import type { CareResult } from '@/bindings/CareResult';
import type { AppsInventory } from '@/bindings/AppsInventory';
import type { CareVitals } from '@/bindings/CareVitals';
import type { CareMonitorStatus } from '@/bindings/CareMonitorStatus';
import type { IconName } from '@/lib/icons';
import type { Section } from './contract';
import { bytes, plural } from '@/lib/format';
import { download } from './cleanup/impact';

export type CacheKind = 'cleanup' | 'privacy';
export type PlanKind = CacheKind | 'copies' | 'leftovers' | 'project';
export const kinds: PlanKind[] = ['cleanup', 'privacy', 'copies', 'leftovers', 'project'];
export type Safety = 'Rebuilds itself' | 'Rebuilds at a cost' | 'Yours to judge' | 'Managed elsewhere' | 'Protected';
export const groups: Record<Safety, IconName> = {
  'Rebuilds itself': 'retry',
  'Rebuilds at a cost': 'history',
  'Yours to judge': 'checklist',
  'Managed elsewhere': 'desktop',
  Protected: 'shield',
};
export function keyFor(source: string) {
  return source.startsWith('Firefox · profile ') ? 'Firefox' : source;
}
export function protectedSource(source: string, ignored: readonly string[]) {
  return source.startsWith('Thumbnail cache') || ignored.includes(keyFor(source));
}
export function classify(item: CareItem, ignored: readonly string[], browser: boolean): Safety {
  if (protectedSource(item.source, ignored)) return 'Protected';
  if (item.keeper) return 'Yours to judge';
  if (!browser && ['VS Code · compiled scripts', 'VSCodium · compiled scripts'].includes(item.source)) return 'Rebuilds itself';
  if (browser || download(item.source)) return 'Rebuilds at a cost';
  return 'Yours to judge';
}

export interface Observations {
  project?: CarePlan | null;
  copies?: CarePlan | null;
  leftovers?: CarePlan | null;
  cleanup?: CarePlan | null;
  privacy?: CarePlan | null;
  storage?: CareVitals | null;
  apps?: AppsInventory | null;
  performance?: CareActivity | null;
  maintenance?: CareMonitorStatus | null;
  recovery?: CareRecovery | null;
}
export const total = (items: readonly CareItem[]) => items.reduce((sum, item) => sum + item.bytes, 0);
export function cacheTotal(plan?: CarePlan | null) {
  return !plan || plan.limited || plan.sources.some((s) => !['Checked', 'Missing'].includes(s.status)) ? null : total(plan.items);
}
export function recoveryTotal(r?: CareRecovery | null) {
  return !r || r.unavailable ? null : r.batches.reduce((n, b) => n + total(b.items), 0);
}
export function eligibleRows(data: Observations, ignore: readonly string[]) {
  const seen = new Set<string>();
  return kinds.flatMap((kind) =>
    (data[kind]?.items ?? []).flatMap((item) => {
      if (seen.has(item.id) || !item.id || !Number.isSafeInteger(item.bytes) || item.bytes < 0) return [];
      seen.add(item.id);
      const safety = classify(item, ignore, kind === 'privacy');
      return [{ kind, item, safety, allowed: safety !== 'Protected' }];
    }),
  );
}
export interface Card {
  id: Section;
  title: string;
  icon: IconName;
  value: string;
  detail: string;
  button: string;
  state: 'quiet' | 'review' | 'attention';
  partial: boolean;
  safety: Safety;
}
export function findings(data: Observations, ignored: readonly string[], recents: boolean | undefined): Card[] {
  const { apps, storage, performance, maintenance } = data;
  const rows = eligibleRows(data, ignored);
  const cache = (kind: CacheKind): Card => {
    const browser = kind === 'privacy';
    const plan = data[kind];
    const items = rows.filter((r) => r.kind === kind && r.allowed).map((r) => r.item);
    const partial = cacheTotal(plan) === null;
    const locked = plan?.sources.find((s) => s.status === 'In use or locked');
    const held = recoveryTotal(data.recovery);
    const ready = plan && (!partial || items.length);
    const reason = locked
      ? 'Quit ' + locked.name.split(' · ')[0] + ' to include its cache.'
      : browser && recents
        ? 'QuireHut remembers recent files.'
        : browser
          ? 'Passwords and sign-ins stay protected.'
          : items.length
            ? 'Check which downloads you still need.'
            : held
              ? bytes(held) + ' is held in Recovery.'
              : partial
                ? 'Some locations could not be checked.'
                : 'No eligible cache files found.';
    return {
      id: kind,
      title: browser ? 'Privacy' : 'System Cleanup',
      icon: browser ? 'shield' : 'layers',
      value:
        plan === undefined
          ? 'Checking…'
          : ready
            ? items.length
              ? bytes(total(items)) + (partial ? ' found' : '')
              : browser && recents
                ? 'Recent list on'
                : 'No eligible files'
            : 'Not fully checked',
      detail: plan === null ? 'Could not check these caches.' : reason,
      button: items.length ? 'Review files' : browser ? 'Review privacy' : 'See details',
      state: total(items) >= 100_000_000 || (!browser && held) ? 'review' : 'quiet',
      partial: partial || (!browser && held === null) || (browser && recents === undefined),
      safety: items.length ? 'Rebuilds at a cost' : 'Protected',
    };
  };
  const startup = apps?.sources.filter((s) => s.kind === 'startup') ?? [];
  const count = startup.reduce((n, s) => n + s.entries.length, 0);
  const seen = startup.some((s) => s.state === 'checked' || s.entries.length);
  const busy = performance?.entries
    .filter((e) => e.cpuPercent !== null)
    .sort((a, b) => (b.cpuPercent ?? 0) - (a.cpuPercent ?? 0))[0];
  const cpu = busy?.cpuPercent;
  const free = storage && !storage.scratchMissing ? storage.scratchFree : null;
  const low = free !== null && free < 1_000_000_000;
  const alert = maintenance?.lowSpace || maintenance?.highCpu;
  const work = storage ? Math.max(storage.draftCount, storage.unsavedCount) : null;
  return [
    cache('cleanup'),
    {
      id: 'storage',
      title: 'Storage',
      icon: 'folder',
      value: free == null ? 'Space unknown' : bytes(free) + ' free',
      detail:
        free === 0
          ? 'The workspace drive is full.'
          : low
            ? 'Less than 1 GB left on the workspace drive.'
            : 'On the drive used for this workspace.',
      button: 'Open Space Map',
      state: low ? 'attention' : 'quiet',
      partial: free == null,
      safety: 'Yours to judge',
    },
    {
      id: 'apps',
      title: 'Apps & Startup',
      icon: 'apps',
      value: seen ? plural(count, 'login entry', 'login entries') : 'Not fully checked',
      detail: seen ? 'These items may start when you sign in.' : 'Could not read the startup list.',
      button: 'Review startup',
      state: 'quiet',
      partial:
        !seen ||
        !!apps?.sources.some(
          (s) => s.state === 'limited' || s.state === 'unavailable' || (s.kind === 'startup' && s.skipped > 0),
        ),
      safety: 'Managed elsewhere',
    },
    {
      id: 'performance',
      title: 'Performance',
      icon: 'sliders',
      value: cpu == null ? 'CPU unknown' : Math.round(cpu) + '% CPU',
      detail:
        busy && cpu != null
          ? cpu > 50
            ? busy.name + ' used most of the processor.'
            : cpu > 0
              ? busy.name + ' led this short sample.'
              : 'No clear cause for a slowdown.'
          : 'No comparable app readings.',
      button: 'Running apps',
      state: cpu != null && cpu > 50 ? 'review' : 'quiet',
      partial: !busy || !!performance?.partial,
      safety: 'Managed elsewhere',
    },
    cache('privacy'),
    {
      id: 'maintenance',
      title: 'Maintenance',
      icon: 'repair',
      value: alert
        ? 'Active warning'
        : work === null
          ? 'Work unknown'
          : work
            ? 'Work to save'
            : storage?.activeCount
              ? plural(storage.activeCount, 'active job')
              : 'No pending work',
      detail: alert
        ? 'Check the latest space and CPU readings.'
        : work
          ? 'Save your work before starting another job.'
          : 'Check the space a new job will need.',
      button: 'Check readiness',
      state: alert ? 'attention' : work ? 'review' : 'quiet',
      partial: !storage || !maintenance || maintenance.error,
      safety: 'Protected',
    },
  ];
}
export function verdict(cards: Card[]) {
  const partial = cards.some((c) => c.partial);
  const count = cards.filter((c) => c.state !== 'quiet').length;
  const title = cards.some((c) => c.state === 'attention')
    ? 'Needs attention'
    : count
      ? 'Worth a look'
      : partial
        ? 'Not fully checked'
        : 'All good';
  return { title, partial, count };
}
export function summarise(result: CareResult, items: CareItem[], expected: 'moved' | 'restored' | 'discarded') {
  const done: CareItem[] = [];
  const skipped: CareItem[] = [];
  const failed: CareItem[] = [];
  items.forEach((item, i) => {
    const row = result.outcomes[i];
    if (!row || row.id !== item.id || row.name !== item.name || row.bytes !== item.bytes) failed.push(item);
    else if (row.status === expected) done.push(item);
    else if (row.status === 'conflict' || row.status === 'skipped') skipped.push(item);
    else failed.push(item);
  });
  return { done, skipped, failed };
}
