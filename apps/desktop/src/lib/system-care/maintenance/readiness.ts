import type { SystemCareSnapshot } from '../contract';
import { gib, assessCapacity, type PeakDemand } from './model';
import { bytes } from '@/lib/format';

export type Goal = 'export' | 'capture' | 'leave' | 'call' | 'presentation' | 'trip';
export const prepare = {
  call: ['Check the sound and picture with a test call.', 'Close unused camera apps. Set a quieter job speed if needed.'],
  presentation: [
    'Share one window. Close personal tabs and preview your slides.',
    'Turn on Do Not Disturb in your system settings.',
  ],
  trip: [
    'Download the files you need yourself and try opening them offline.',
    'Confirm a separate backup and charge the device.',
  ],
} as const;

export function readiness(
  snapshot: SystemCareSnapshot,
  goal: Goal,
  work: { paused: boolean; capture: boolean; busy: boolean; unsaved: boolean },
) {
  const files = work.unsaved || snapshot.unsavedCount > 0 || snapshot.draftCount > 0 || work.capture;
  const active = snapshot.activeCount > 0 || work.busy || work.paused;
  const missing = snapshot.scratchMissing || snapshot.scratchFree === null;
  const full = !missing && snapshot.scratchFree === 0;
  const power = snapshot.onBattery === true;
  const task = {
    capture: 'recording',
    export: 'export',
    leave: 'session',
    trip: 'trip',
    call: 'call',
    presentation: 'presentation',
  }[goal];
  const action = files
    ? 'Save unfinished work'
    : active
      ? 'Review ongoing work'
      : goal === 'leave'
        ? 'Check your saved results'
        : missing
          ? 'Check your temporary folder'
          : full
            ? 'This computer’s drive is full'
            : power
              ? 'Consider external power'
              : goal === 'call' || goal === 'presentation' || goal === 'trip'
                ? 'Review your ' + task + ' checklist'
                : 'Estimate the space you’ll need';
  const conditions = [
    {
      label: 'Unsaved work',
      icon: 'save',
      value: work.capture
        ? 'Capture to save'
        : work.unsaved
          ? 'Work to save'
          : snapshot.unsavedCount + ' unsaved · ' + snapshot.draftCount + ' drafts',
      attention: files,
      detail: files
        ? 'Save your work in the original tool. A draft can still need attention.'
        : 'No unsaved work in this reading.',
    },
    {
      label: 'QuireHut jobs',
      icon: 'batch',
      value: work.paused
        ? 'Paused jobs'
        : snapshot.activeCount
          ? snapshot.activeCount + ' unfinished'
          : work.busy
            ? 'Work in progress'
            : 'No unfinished jobs',
      attention: active,
      detail: work.paused
        ? 'Your pauses remain in place. Check Batch before closing.'
        : active
          ? goal === 'capture'
            ? 'Other jobs can compete with your recording. Review job speed.'
            : 'Wait for any saves or transfers to finish.'
          : 'No active queue conflict observed.',
    },
    ...(goal === 'leave'
      ? ([
          {
            label: 'Recovery',
            icon: 'history',
            value: snapshot.recoveryCount === null ? 'Unknown' : snapshot.recoveryCount + ' markers',
            attention: false,
            detail: 'Open the saved copies to check them. A recovery marker cannot prove that a file can be restored.',
          },
        ] as const)
      : ([
          {
            label: 'Temporary space',
            icon: 'folder',
            value: missing ? 'Unavailable' : bytes(snapshot.scratchFree!) + ' free',
            attention: missing || full,
            detail: missing
              ? 'Review the temporary folder in Settings, then refresh.'
              : full
                ? 'Choose another place for temporary work in Settings, then refresh.'
                : goal === 'export' || goal === 'capture'
                  ? 'Check your ' + task + ' size and any space needed while working.'
                  : 'Leave room for temporary files.',
          },
          {
            label: 'Power',
            icon: 'desktop',
            value: snapshot.onBattery === null ? 'Unavailable' : power ? 'On battery' : 'External power',
            attention: power || snapshot.onBattery === null,
            detail: power
              ? 'Plug in for a long ' + task + '.'
              : snapshot.onBattery === null
                ? 'Check power before a long ' + task + '.'
                : 'Power was connected at the last reading.',
          },
        ] as const)),
  ] as const;
  return { conditions, action, active };
}

/** Compare alternatives against the same snapshot. A second job still needs a fresh measurement. */
export function capacityOptions(snapshot: SystemCareSnapshot, demands: readonly PeakDemand[], now: number) {
  const full = assessCapacity(snapshot, demands, now);
  if (full.expired || !full.shortfall) return null;
  const first = demands.filter((d) => d.id !== 'other');
  const alone = first.length === demands.length ? null : assessCapacity(snapshot, first, now);
  const remaining = alone && !alone.incomplete ? alone.shortfall : null;
  const temporary = full.pools.find((p) => p.name === 'temporary');
  const shared = full.pools.find((p) => p.name === 'shared');
  const primary = demands.find((d) => d.id === 'output')?.bytes;
  const minimum =
    shared && shared.available !== null && shared.needed !== null && primary !== undefined
      ? Math.max(0, shared.needed - primary - shared.available)
      : temporary?.shortfall;
  return {
    remaining,
    move: full.incomplete
      ? 'Confirm which drives share space before switching destinations.'
      : minimum
        ? 'Moving only the finished file still leaves ' + gib(minimum) + ' to find on the original drive.'
        : 'A separate drive for the finished file may help. Check space there first.',
  };
}
