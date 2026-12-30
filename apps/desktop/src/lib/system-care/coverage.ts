import { toolToClose } from './cleanup/impact';
import type { CarePlan } from '@/bindings/CarePlan';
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

export function waitingCaches(...plans: (CarePlan | null | undefined)[]) {
  return plans.flatMap(
    (plan) =>
      plan?.sources.flatMap((s) => {
        const prefix = plan.limited || s.status === 'Partial' ? 'At least ' : '';
        return [
          ...(s.name === 'Project builds' && s.status === 'In use or locked'
            ? ['Build folders of projects · Not checked. Quit Node, Python and other build tools, then check again.']
            : []),
          ...(s.name === 'Project builds' && s.status === 'Partial'
            ? ['Build folders of projects · Only part of your project folders was checked.']
            : []),
          ...(s.waiting?.locked
            ? [
                `${s.name} · ${prefix}${bytes(s.waiting.locked)} locked. Close ${toolToClose(s.name) || 'the app'} and check again.`,
              ]
            : toolToClose(s.name) && s.status === 'In use or locked'
              ? [`${s.name} · Left alone. Close ${toolToClose(s.name)} and check again.`]
              : []),
          ...(s.waiting?.recent ? [s.name + ' · ' + prefix + bytes(s.waiting.recent) + ' too recent.'] : []),
        ];
      }) ?? [],
  );
}
