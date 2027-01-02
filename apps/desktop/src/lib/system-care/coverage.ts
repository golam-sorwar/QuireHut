import { toolToClose } from './cleanup/impact';
import type { CarePlan } from '@/bindings/CarePlan';
import type { CareReason } from '@/bindings/CareReason';
import type { CareSource } from '@/bindings/CareSource';
import type { CareVitals } from '@/bindings/CareVitals';
import { bytes, plural } from '@/lib/format';

const GB = 1_000_000_000;
export function spaceLevel(free?: number | null, capacity?: number | null) {
  if (free == null || free < 0 || !Number.isSafeInteger(free)) return 'unknown';
  if (!free) return 'full';
  if (free < 5 * GB) return 'urgent';
  if (!capacity || capacity < free) return 'unknown';
  return free < Math.min(capacity / 10, 15 * GB) ? 'low' : 'normal';
}

export function warningLimit(vitals?: CareVitals | null) {
  const capacity = vitals?.scratchCapacity;
  const threshold = capacity ? Math.max(5 * GB, Math.min(15 * GB, capacity / 10)) : 5 * GB;
  return Math.ceil(threshold / 1024 ** 3);
}

export type PlaceState =
  'in-use' | 'recent' | 'protected' | 'access' | 'partial' | 'unavailable' | 'unknown' | 'missing' | 'empty' | 'complete';
export const placeTitles: Record<PlaceState, string> = {
  'in-use': 'In use or locked',
  recent: 'Too new',
  protected: 'Protected',
  access: 'Access needed',
  partial: 'Only partly checked',
  unavailable: 'Not available',
  unknown: 'Could not verify',
  missing: 'Not found',
  empty: 'Checked · no matches',
  complete: 'Checked · files found',
};
const excluded: Record<CareReason, [PlaceState, string]> = {
  private: ['protected', 'It holds a key, a certificate, private settings or a repository. Look through it yourself.'],
  tracked: ['protected', 'Git keeps files of it, or does not ignore it. Check it in Git before you remove anything.'],
  recent: ['recent', 'Someone worked on it lately. Check again when the work is finished.'],
  denied: ['access', 'The system refused access to a part of it. Review permissions, then check again.'],
  large: ['partial', 'It has more files than one check reads. Clean it with the tool that made it.'],
  unreadable: ['partial', 'A part of it could not be read. Look at the folder yourself.'],
};

/** A missing folder is a result. A folder we couldn't read is not. Recent files are deliberate exclusions. */
export function incomplete(plan?: CarePlan | null) {
  return (
    !plan ||
    plan.limited ||
    plan.sources.some(
      (s) =>
        !['Checked', 'Missing'].includes(s.status) ||
        !!s.waiting?.locked ||
        s.excluded?.some(({ reason }) => ['denied', 'unreadable', 'large'].includes(reason)),
    ) ||
    plan.items.some((item) => !item.decision || item.open?.length)
  );
}

export function browserCheck(plan?: CarePlan | null) {
  if (!plan) return 'Not checked';
  const checked = new Set(plan.sources.filter((s) => s.status === 'Checked').map((s) => s.name.split(' · ')[0]));
  const gap = incomplete(plan);
  if (!checked.size) return gap ? 'Not fully checked' : 'No cache found';
  return (gap ? 'At least ' : '') + plural(checked.size, 'browser') + ' checked';
}

function explain(source: CareSource): [PlaceState, string] | undefined {
  switch (source.status) {
    case 'Checked':
    case 'Missing':
    case 'In use or locked':
      return;
    case 'Permission needed':
      return ['access', 'This check needs your permission. Review access or leave this location out.'];
    case 'Not allowed':
      return ['access', 'The system denied access. Leave this location out or review its permissions.'];
    case 'Partial':
      return ['partial', 'Only part of this location was checked. There may be more files.'];
    case 'Missing or unavailable':
      return ['unavailable', 'This location could not be reached. Check again when it is available.'];
    default:
      return source.status.startsWith('Unverified')
        ? [
            'unknown',
            'QuireHut couldn’t verify this cache. Use the app’s own settings. In a browser, clear only cached files, not cookies, history or passwords.',
          ]
        : ['unknown', 'QuireHut couldn’t verify this location. Leave it in place and check again later.'];
  }
}

/** Keep each blocked location with its reason, even when another location returned files. */
export function places(...plans: (CarePlan | null | undefined)[]) {
  const rows: { state: PlaceState; name: string; words: string; bytes?: string }[] = [];
  const empty: string[] = [];
  const complete: string[] = [];
  let missing = 0;
  for (const plan of plans) {
    if (!plan) continue;
    if (plan.limited && !plan.sources.some((s) => s.status === 'Partial'))
      rows.push({ state: 'partial', name: 'Check limit reached', words: 'Only part of these locations was checked.' });
    const unknown = new Set<string>();
    const active = new Set<string>();
    const blocked = new Map<string, Set<string>>();
    for (const { source, decision, open } of plan.items) {
      if (!decision) unknown.add(source);
      else if (open?.length) active.add(source);
      else if (!decision.eligible) {
        const reasons = blocked.get(source) ?? new Set<string>();
        reasons.add(decision.reason);
        blocked.set(source, reasons);
      }
    }
    for (const name of unknown)
      rows.push({ state: 'unknown', name, words: 'QuireHut couldn’t verify which files can move. They stay in place.' });
    for (const name of active)
      rows.push({ state: 'in-use', name, words: 'A program may be using these files. Wait for it to finish, then check again.' });
    for (const [name, reasons] of blocked) rows.push({ state: 'protected', name, words: [...reasons].join(' ') });
    for (const source of plan.sources) {
      const { status, waiting } = source;
      const builds = source.name === 'Project builds';
      const name = builds ? 'Build folders of projects' : source.name;
      const least = plan.limited || status === 'Partial' ? 'At least ' : '';
      const close = toolToClose(source.name) || (source.name.includes(' · ') ? source.name.split(' · ')[0] : 'the app');
      const add = (state: PlaceState, words: string) => rows.push({ state, name, words });
      if (waiting?.locked) add('in-use', `${least}${bytes(waiting.locked)} locked. Close ${close} and check again.`);
      else if (status === 'In use or locked')
        add(
          'in-use',
          builds
            ? 'Not checked. Quit Cargo, npm and other build tools, then check again.'
            : `Left alone. Close ${close} and check again.`,
        );
      if (waiting?.recent) add('recent', `${least}${bytes(waiting.recent)} too recent. They appear here when they are older.`);
      for (const { name, reason, bytes: size } of source.excluded ?? []) {
        const [state, words] = excluded[reason];
        rows.push({ state, name, words, ...(size ? { bytes: (reason === 'large' ? 'At least ' : '') + bytes(size) } : {}) });
      }
      const issue = explain(source);
      if (issue) add(...issue);
      else if (status === 'Missing') missing++;
      else if (status === 'Checked' && !unknown.has(source.name) && !active.has(source.name) && !waiting?.locked) {
        if (source.count) complete.push(name);
        else if (!waiting?.recent && !source.excluded?.length) empty.push(name);
      }
    }
  }
  if (empty.length) rows.push({ state: 'empty', name: [...new Set(empty)].join(', '), words: 'No matching files here.' });
  if (complete.length)
    rows.push({ state: 'complete', name: [...new Set(complete)].join(', '), words: 'Review the files before deciding.' });
  if (missing) rows.push({ state: 'missing', name: plural(missing, 'location'), words: 'Not found in the usual place.' });
  return (Object.keys(placeTitles) as PlaceState[]).flatMap((state) => {
    const found = rows.filter((row) => row.state === state);
    return found.length ? [{ state, title: placeTitles[state], rows: found }] : [];
  });
}

export function coverageGaps(...plans: (CarePlan | null | undefined)[]) {
  return places(...plans).filter((g) => ['access', 'in-use', 'partial', 'unavailable', 'unknown'].includes(g.state));
}

/** What an open program or a recent change keeps in place. */
export function waitingCaches(...plans: (CarePlan | null | undefined)[]) {
  return places(...plans)
    .filter(({ state }) => state === 'in-use' || state === 'recent')
    .flatMap(({ rows }) => rows.map((row) => `${row.name} · ${row.words}`));
}
