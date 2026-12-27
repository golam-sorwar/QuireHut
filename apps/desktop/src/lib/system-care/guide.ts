import type { IconName } from '@/lib/icons';
import type { SystemCareSnapshot } from './contract';
import { stale } from './maintenance/model';
import { bytes } from '@/lib/format';

export const goals = [
  { id: 'space', label: 'Free up space', icon: 'folder' },
  { id: 'slow', label: 'A slow computer', icon: 'desktop' },
  { id: 'launch', label: 'An app keeps opening', icon: 'apps' },
  { id: 'export', label: 'Prepare for a big job', icon: 'batch' },
  { id: 'photos', label: 'Organise photos', icon: 'image' },
  { id: 'privacy', label: 'Protect my privacy', icon: 'shield' },
] as const satisfies readonly { id: string; label: string; icon: IconName }[];
export type Goal = (typeof goals)[number]['id'];
export const destinations = {
  files: ['storage', 'large', 'Find large files'],
  copies: ['storage', 'copies', 'Compare files and photos'],
  growth: ['storage', 'growth', 'Track folder size'],
  startup: ['apps', 'startup', 'Check login items'],
  helpers: ['apps', 'background', 'Look for background helpers'],
  activity: ['performance', 'activity', 'See what’s busy'],
  processes: ['performance', 'processes', 'Check running apps'],
  preview: ['performance', 'previews', 'Review unused previews'],
  ready: ['maintenance', 'ready', 'Check job readiness'],
  capacity: ['maintenance', 'space', 'Estimate space'],
  sharing: ['privacy', 'sharing', 'Inspect a file before sharing'],
  site: ['privacy', 'site', 'Review a site reset'],
  cache: ['cleanup', 'caches', 'Review older caches'],
  protected: ['cleanup', 'protected', 'See protected work'],
} as const;
export type Destination = keyof typeof destinations;

export function recommendedGoal(snapshot: SystemCareSnapshot | null, now: number): Goal {
  if (!snapshot || stale(snapshot, now)) return 'space';
  if (snapshot.scratchMissing || snapshot.scratchFree === 0 || snapshot.unsavedCount > 0 || snapshot.draftCount > 0)
    return 'export';
  if (snapshot.activeCount > 0 || (snapshot.freeMemoryMiB !== null && snapshot.freeMemoryMiB < 512)) return 'slow';
  return 'space';
}
export function recommend(
  goal: Goal,
  snapshot: SystemCareSnapshot | null,
  now: number,
): { title: string; why: string; primary: Destination; other: Destination } {
  const info = snapshot && !stale(snapshot, now) ? snapshot : null;
  const unsaved = info && (info.unsavedCount > 0 || info.draftCount > 0);
  switch (goal) {
    case 'space':
      if (unsaved)
        return {
          title: 'Save your work first',
          why: 'QuireHut has unsaved work or drafts. Review what’s protected before moving anything.',
          primary: 'protected',
          other: 'files',
        };
      if (info?.folder)
        return {
          title: 'Explore the selected folder',
          why: 'Check its largest items first. Compare sizes over time to see what grows back.',
          primary: 'files',
          other: 'growth',
        };
      return {
        title: 'Start with the largest files',
        why:
          info?.scratchFree != null && !info.scratchMissing
            ? bytes(info.scratchFree) + ' free on the temporary drive. Check the drive you need before choosing what to move.'
            : 'Select a local folder to see where the space went. Moving files into Recovery frees no space.',
        primary: 'files',
        other: 'cache',
      };
    case 'slow':
      if (info?.activeCount)
        return {
          title: 'QuireHut has work in progress',
          why: 'Mark the slowdown during a check and compare it with your queue. Other apps may also be busy.',
          primary: 'activity',
          other: 'processes',
        };
      if (info?.freeMemoryMiB != null && info.freeMemoryMiB < 512 && !unsaved)
        return {
          title: 'Available memory looks low',
          why: 'Check which apps are using memory. If you have idle previews, you can release them without changing your files.',
          primary: 'processes',
          other: 'preview',
        };
      return {
        title: 'Check activity during the delay',
        why: 'Compare processor and memory use across running apps. A short spike may be normal.',
        primary: 'processes',
        other: 'activity',
      };
    case 'export':
      if (info?.scratchMissing || info?.scratchFree === 0)
        return {
          title: info.scratchMissing ? 'Temporary storage is unavailable' : 'The temporary drive is full',
          why: 'Check the temporary folder in Settings. A different save location can still use the same temporary space.',
          primary: 'capacity',
          other: 'files',
        };
      return {
        title: unsaved ? 'Save unfinished work first' : 'Check the space you’ll need',
        why: info?.onBattery
          ? 'You’re on battery power. Consider plugging in for a long job. Check both temporary and output space.'
          : 'Check open work and estimate the space needed while temporary files and the result exist together.',
        primary: 'ready',
        other: 'capacity',
      };
    case 'photos':
      return {
        title: 'Compare before choosing',
        why: 'Start with one local folder. Turn on similar photos to compare previews. Keep original files and their edits together.',
        primary: 'copies',
        other: 'files',
      };
    case 'privacy':
      return {
        title: 'Choose what you want to protect',
        why: 'Look for hidden details in a PDF or photo. For a website, review what a reset might sign you out of.',
        primary: 'sharing',
        other: 'site',
      };
    case 'launch':
      return {
        title: 'Check what can open at login',
        why: 'A login entry can reopen an app. If it’s missing, check for a helper or a restored session.',
        primary: 'startup',
        other: 'helpers',
      };
  }
}
