import { coverageGaps, incomplete, spaceLevel } from './coverage';
import { appSummary, sourceGap } from './apps/summary';
import { speedVerdict } from './performance/accuracy';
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

export type CacheKind = 'cleanup' | 'privacy';
export type PlanKind = CacheKind | 'copies' | 'leftovers' | 'project' | 'folders';
export const kinds: PlanKind[] = ['cleanup', 'privacy', 'copies', 'leftovers', 'project', 'folders'];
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
// Match the broker's collision numbers. A literal name such as Work (2) stays separate.
function collisionTitle(source: string) {
  const match = /^(Chrome|Chromium|Edge|Brave|Vivaldi) · (.+) \(([2-9]|1[0-2])\)$/u.exec(source);
  const [, product, profile] = match ?? [];
  if (!product || !profile) return;
  if (
    [...profile].length === 40 ||
    profile.includes('\uFFFD') ||
    profile === 'profiles' ||
    profile.endsWith(' · Flatpak') ||
    (['Chromium', 'Brave', 'Vivaldi'].includes(product) && profile.endsWith(' · Snap'))
  )
    return `${product} · ${profile}`;
}
export function protectedSource(source: string, ignored: readonly string[]) {
  if (!ignored.length) return false;
  if (ignored.includes(keyFor(source)) || ignored.includes(source)) return true;
  const title = collisionTitle(source);
  return ignored.some((label) => {
    const other = collisionTitle(label);
    return title === label || other === source || (title !== undefined && title === other);
  });
}
export function classify(item: CareItem, ignored: readonly string[]): Safety {
  const decision = item.decision;
  if (decision?.eligible !== true || protectedSource(item.source, ignored)) return 'Protected';
  if (decision.suggested && decision.reversible && decision.destination === 'recovery') return 'Rebuilds itself';
  if (decision.group === 'packages' || decision.group === 'browser') return 'Rebuilds at a cost';
  return 'Yours to judge';
}

export interface Observations {
  project?: CarePlan | null;
  copies?: CarePlan | null;
  leftovers?: CarePlan | null;
  /** Whole build folders, whole tool caches and old installers. They only go to the Trash. */
  folders?: CarePlan | null;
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
  return !plan || incomplete(plan) ? null : total(plan.items);
}
export function recoveryTotal(r?: CareRecovery | null) {
  return !r || r.unavailable ? null : r.batches.reduce((n, b) => n + total(b.items), 0);
}
export function eligibleRows(data: Observations, ignore: readonly string[]) {
  const seen = new Set<string>();
  const rows: { kind: PlanKind; item: CareItem; safety: Safety; allowed: boolean }[] = [];
  for (const kind of kinds) {
    for (const item of data[kind]?.items ?? []) {
      if (seen.has(item.id) || !item.id || !Number.isSafeInteger(item.bytes) || item.bytes < 0) continue;
      seen.add(item.id);
      const safety = classify(item, ignore);
      rows.push({ kind, item, safety, allowed: safety !== 'Protected' });
    }
  }
  return rows;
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
export function findings(
  data: Observations,
  ignored: readonly string[],
  recents: boolean | undefined,
  rows = eligibleRows(data, ignored),
): Card[] {
  const { apps, storage, performance, maintenance } = data;
  const held = recoveryTotal(data.recovery);
  const caches: Record<CacheKind, { count: number; size: number; safety?: Safety }> = {
    cleanup: { count: 0, size: 0 },
    privacy: { count: 0, size: 0 },
  };
  for (const { kind, allowed, item, safety } of rows) {
    if (!allowed || (kind !== 'cleanup' && kind !== 'privacy')) continue;
    const entry = caches[kind];
    entry.count++;
    entry.size += item.bytes;
    entry.safety = entry.safety && entry.safety !== safety ? 'Yours to judge' : safety;
  }
  const cache = (kind: CacheKind): Card => {
    const browser = kind === 'privacy';
    const plan = data[kind];
    const { count, size, safety } = caches[kind];
    const folders = browser ? undefined : data.folders;
    const partial = incomplete(plan) || (folders !== undefined && incomplete(folders));
    const gap = partial && coverageGaps(plan, folders)[0]?.rows[0];
    const ready = plan && (!partial || count);
    const reason = gap
      ? `${gap.name} · ${gap.words}`
      : folders === null
        ? 'Could not check build folders and installers.'
        : browser && recents
          ? 'QuireHut remembers recent files.'
          : browser
            ? 'Passwords and sign-ins stay protected.'
            : count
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
            ? count
              ? (partial ? 'At least ' : '') + bytes(size)
              : browser && recents
                ? 'Recent list on'
                : 'No eligible files'
            : 'Not fully checked',
      detail: plan === null ? 'Could not check these caches.' : reason,
      button: count ? 'Review files' : browser ? 'Review privacy' : 'See details',
      state: size >= 100_000_000 || (!browser && held) ? 'review' : 'quiet',
      partial: partial || (!browser && held === null) || (browser && recents === undefined),
      safety: safety ?? 'Protected',
    };
  };
  const startup = apps?.sources.filter((s) => s.kind === 'startup') ?? [];
  const { startup: count, loginGaps } = appSummary(apps);
  const seen = startup.some((s) => s.state === 'checked' || s.entries.length);
  const applicationSources = apps?.sources.filter((source) => source.kind === 'app') ?? [];
  const principalGap = !seen || !applicationSources.some((s) => s.state === 'checked' || s.entries.length);
  const speed = speedVerdict(performance, !!storage?.activeCount);
  const cpu = performance?.totalCpuPercent;
  const cpuUnknown = cpu == null || !Number.isFinite(cpu) || cpu < 0 || cpu > 100;
  const free = storage && !storage.scratchMissing ? storage.scratchFree : null;
  const level = spaceLevel(free, storage?.scratchCapacity);
  const low = ['full', 'low', 'urgent'].includes(level);
  const homeLow = !!maintenance?.homeLowSpace;
  const alert = maintenance?.lowSpace || homeLow || maintenance?.highCpu;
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
            ? level === 'urgent'
              ? 'Under 5 GB left on the workspace drive.'
              : 'Space is low on the workspace drive.'
            : 'On the drive used for this workspace.',
      button: 'Open Space Map',
      state: low ? 'attention' : 'quiet',
      partial: level === 'unknown',
      safety: 'Yours to judge',
    },
    {
      id: 'apps',
      title: 'Apps & Startup',
      icon: 'apps',
      value:
        seen && (count || !loginGaps)
          ? (loginGaps ? 'At least ' : '') + plural(count, 'login entry', 'login entries')
          : 'Not fully checked',
      detail: seen ? 'Registrations can include disabled items.' : 'Could not read the startup list.',
      button: 'Review startup',
      state: 'quiet',
      partial: principalGap || !!apps?.sources.some(sourceGap),
      safety: 'Managed elsewhere',
    },
    {
      id: 'performance',
      title: 'Performance',
      icon: 'sliders',
      value: cpuUnknown ? 'CPU unknown' : Math.round(cpu) + '% CPU',
      detail: speed.detail,
      button: 'Running apps',
      state: ['Busy', 'Short of memory', 'Warm'].includes(speed.label) ? 'review' : 'quiet',
      partial:
        cpuUnknown ||
        !!performance?.limited ||
        !!performance?.partial ||
        !!performance?.memoryMissing ||
        !!performance?.changed ||
        !!performance?.skipped,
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
        ? homeLow
          ? 'Your home drive is low on space.'
          : 'Check the latest space and CPU readings.'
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
/** Answers of the broker that say that an item was left as it was. */
const unchanged = new Set(['conflict', 'skipped', 'stopped', 'untrashed', 'in-use', 'ask']);
export function summarise(result: CareResult, items: CareItem[], expected: 'moved' | 'restored' | 'discarded' | 'trashed') {
  const done: CareItem[] = [];
  const skipped: CareItem[] = [];
  const failed: CareItem[] = [];
  items.forEach((item, i) => {
    const row = result.outcomes[i];
    if (!row || row.id !== item.id || row.name !== item.name || row.bytes !== item.bytes) failed.push(item);
    else if (row.status === expected) done.push(item);
    else if (unchanged.has(row.status)) skipped.push(item);
    else failed.push(item);
  });
  return { done, skipped, failed };
}
