import { toolToClose } from './cleanup/impact';
import type { CarePlan } from '@/bindings/CarePlan';
import type { CareReason } from '@/bindings/CareReason';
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

export function browserCheck(plan?: CarePlan | null) {
  if (!plan) return 'Not checked';
  const checked = new Set(plan.sources.filter((s) => s.status === 'Checked').map((s) => s.name.split(' · ')[0]));
  const gap = plan.limited || plan.sources.some((s) => !['Checked', 'Missing'].includes(s.status));
  if (!checked.size) return gap ? 'Not fully checked' : 'No cache found';
  return (gap ? 'At least ' : '') + plural(checked.size, 'browser') + ' checked';
}

export type PlaceState = 'in-use' | 'recent' | 'protected' | 'access' | 'partial' | 'unavailable' | 'empty';
export const placeTitles: Record<PlaceState, string> = {
  'in-use': 'In use',
  recent: 'Too new',
  protected: 'Protected',
  access: 'No access',
  partial: 'Only partly checked',
  unavailable: 'Not available',
  empty: 'Nothing to clean',
};
const excluded: Record<CareReason, [PlaceState, string]> = {
  private: ['protected', 'It holds a key, a certificate, private settings or a repository. Look through it yourself.'],
  tracked: ['protected', 'Git keeps files of it, or does not ignore it. Check it in Git before you remove anything.'],
  recent: ['recent', 'Someone worked on it lately. Check again when the work is finished.'],
  denied: ['access', 'The system refused access to a part of it. Review permissions, then check again.'],
  large: ['partial', 'It has more files than one check reads. Clean it with the tool that made it.'],
  unreadable: ['partial', 'A part of it could not be read. Look at the folder yourself.'],
};

/** Every place that gave nothing or not everything, with its reason and what to do next. */
export function places(...plans: (CarePlan | null | undefined)[]) {
  const rows: { state: PlaceState; name: string; words: string; bytes?: string }[] = [];
  const empty: string[] = [];
  let missing = 0;
  for (const plan of plans)
    for (const source of plan?.sources ?? []) {
      const { status, waiting } = source;
      const builds = source.name === 'Project builds';
      const name = builds ? 'Build folders of projects' : source.name;
      const least = plan!.limited || status === 'Partial' ? 'At least ' : '';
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
      if (status === 'Permission needed' || status === 'Not allowed')
        add('access', 'QuireHut may not look here. Review permissions, or leave it out.');
      else if (status === 'Partial')
        add(
          'partial',
          builds ? 'Only part of your project folders was checked.' : 'Found files are real, but there can be more.',
        );
      else if (status === 'Missing') missing++;
      else if (status === 'Checked') {
        if (!source.count && !waiting?.locked && !waiting?.recent && !source.excluded?.length) empty.push(name);
      } else if (status.startsWith('Unverified'))
        add('unavailable', 'QuireHut does not know how this cache is stored. Clear it in the app that made it.');
      else if (status !== 'In use or locked')
        add('unavailable', 'It could not be read. Check again when its drive is connected.');
    }
  if (empty.length)
    rows.push({ state: 'empty', name: [...new Set(empty)].join(', '), words: 'Checked. Nothing old enough to move.' });
  if (missing) rows.push({ state: 'empty', name: plural(missing, 'other place'), words: 'Not on this computer.' });
  return (Object.keys(placeTitles) as PlaceState[]).flatMap((state) => {
    const found = rows.filter((row) => row.state === state);
    return found.length ? [{ state, title: placeTitles[state], rows: found }] : [];
  });
}

/** What an open program or a recent change keeps in place. */
export function waitingCaches(...plans: (CarePlan | null | undefined)[]) {
  return places(...plans)
    .filter(({ state }) => state === 'in-use' || state === 'recent')
    .flatMap(({ rows }) => rows.map((row) => `${row.name} · ${row.words}`));
}
