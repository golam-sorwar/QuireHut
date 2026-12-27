import type { JobItem } from '@/bindings/JobItem';
import type { JobSnapshot } from '@/bindings/JobSnapshot';
import type { Resource } from '@/bindings/Resource';
import { doing, plural } from '@/lib/format';
import type { SystemCareSnapshot } from '../contract';

export const jobLimit = 32;
export const fileLimit = 256;

export const speeds: Record<Resource, string> = { auto: 'Automatic', eco: 'Quiet', balanced: 'Balanced', fast: 'Fast' };

export const policies: Record<Resource, string> = {
  auto: 'Up to four files, depending on processor and memory limits.',
  eco: 'One file at a time.',
  balanced: 'Up to two files at a time.',
  fast: 'Up to six files at a time.',
};

function stage(item: JobItem) {
  if (item.phase === 'stopping' && item.state !== 'cancelled') return 'Stopping';
  if (item.held) return 'Held';
  switch (item.state) {
    case 'queued':
      return 'Waiting';
    case 'running':
      return item.phase ? 'Processing' : 'Worker started';
    case 'verifying':
      return 'Checking';
    case 'committing':
      return 'Saving';
    case 'paused':
      return 'Paused before start';
    case 'completed':
      return 'Completed';
    case 'cancelled':
      return 'Cancelled';
    case 'failed':
      return 'Failed';
  }
}

function describe(item: JobItem, id: string, job: number, index: number) {
  const phase = stage(item);
  const started = phase === 'Processing' || phase === 'Checking';
  const seconds = item.pace?.seconds;
  return {
    id,
    job,
    index,
    label: `Job ${job} · File ${index + 1}`,
    phase,
    step: started ? doing(item.phase, item.done, item.total, '') : '',
    active: started || phase === 'Saving' || phase === 'Worker started' || phase === 'Stopping',
    seconds: seconds !== undefined && Number.isFinite(seconds) && seconds >= 0 ? seconds : null,
  };
}

export type FileReview = ReturnType<typeof describe>;

/** Keep only the fields needed for this view. The order of the store is never the queue order. */
export function reviewQueue(jobs: ReadonlyMap<string, JobSnapshot>) {
  const files: FileReview[] = [];
  const waiting = new Map<string, number>();
  const paused = new Set<string>();
  let partial = jobs.size > jobLimit;
  let job = 0,
    running = 0,
    queued = 0,
    held = 0,
    stopped = 0,
    timed = 0,
    seconds = 0;
  for (const [id, snapshot] of jobs) {
    if (job === jobLimit || files.length === fileLimit) {
      partial = true;
      break;
    }
    job++;
    if (snapshot.state === 'paused') paused.add(id);
    for (const [index, item] of snapshot.items.entries()) {
      if (files.length === fileLimit) {
        partial = true;
        break;
      }
      const file = describe(item, id, job, index);
      files.push(file);
      if (file.active) running++;
      if (file.phase === 'Held') held++;
      if (file.phase === 'Paused before start') stopped++;
      if (file.phase === 'Waiting') {
        queued++;
        if (!paused.has(id)) waiting.set(id, job);
      }
      if (file.seconds !== null) {
        timed++;
        seconds += file.seconds;
      }
    }
  }
  return { files, waiting, paused, partial, running, queued, held, stopped, timed, workerSeconds: timed ? seconds : null };
}

type Review = ReturnType<typeof reviewQueue>;

/** A missing job could be ahead of everything in this window. Never project job order onto file indices. */
export function firstWaiting(queue: Review, order: readonly string[]): number | null {
  if (queue.partial || order.length > jobLimit) return null;
  let first: number | null = null;
  const seen = new Set<string>();
  for (const id of order) {
    if (queue.paused.has(id)) continue;
    const job = queue.waiting.get(id);
    if (!job) return null;
    seen.add(id);
    first ??= job;
  }
  return seen.size === queue.waiting.size ? first : null;
}

export function explanation(file: FileReview, first: number | null, paused: boolean) {
  switch (file.phase) {
    case 'Waiting':
      if (paused) return 'Paused. Resume this job in Batch.';
      if (first === null) return 'Waiting. Check the queue order in Batch.';
      if (first !== file.job) return `Job ${first} has the first unpaused file. This file must wait its turn.`;
      return 'This job is first. The exact cause of the delay is unknown.';
    case 'Held':
      return 'This paused worker keeps its estimated memory reservation and any reserved encoder slot.';
    case 'Paused before start':
      return 'This file has not started. Resume it in Batch.';
    case 'Worker started':
      return 'Waiting for the first progress update.';
    case 'Processing':
      return 'Progress covers the current step.';
    case 'Checking':
      return 'Checking the result.';
    case 'Saving':
      return 'Saving the output or draft.';
    case 'Stopping':
      return 'Stopping the worker.';
    case 'Completed':
      return 'Finished. Open the original tool for results or drafts.';
    case 'Cancelled':
      return 'Cancelled. Check the original tool before retrying.';
    case 'Failed':
      return 'Open the original tool to review the error.';
  }
}

export function pauseNote(platform?: string) {
  if (platform === 'windows') return 'On Windows, a file in progress finishes before the pause takes effect.';
  if (platform === 'linux' || platform === 'macos')
    return 'Pausing can hold a worker in place. It can keep its memory reservation while paused.';
  return 'Depending on the system, a file in progress can pause or finish first.';
}

export function memoryLabel(platform: string) {
  return platform === 'macos' ? 'Available memory (est.)' : 'Available memory';
}

export function readings(snapshot: SystemCareSnapshot) {
  const missing = ['macos', 'windows', 'linux'].includes(snapshot.platform) ? 'Unavailable' : 'Unsupported';
  return [
    {
      label: memoryLabel(snapshot.platform),
      value: snapshot.freeMemoryMiB === null ? missing : `${snapshot.freeMemoryMiB.toLocaleString()} MiB`,
    },
    { label: 'Processor capacity (estimate)', value: plural(snapshot.cores, 'thread') },
    { label: 'Queue memory estimate', value: snapshot.reservedMemoryMiB.toLocaleString() + ' MiB' },
    { label: 'Encoder slots reserved', value: snapshot.encoderSlots.toLocaleString() },
    { label: 'Unfinished items', value: snapshot.activeCount.toLocaleString() },
    { label: 'Power source', value: snapshot.onBattery === null ? missing : snapshot.onBattery ? 'Battery' : 'External power' },
  ];
}

export interface Timeline {
  id: string;
  index: number;
  start: number;
  latest: number;
  changes: { phase: FileReview['phase']; elapsed: number }[];
}

/** Times are receipt times on this page. Job events can coalesce. Never infer unseen stages or a rate. */
export function observe(previous: Timeline | null, file: FileReview, now: number): Timeline {
  const was = previous?.changes.at(-1)?.phase;
  const retry = was !== file.phase && (was === 'Failed' || was === 'Cancelled' || was === 'Completed');
  if (!previous || previous.id !== file.id || previous.index !== file.index || now < previous.latest || retry) {
    return { id: file.id, index: file.index, start: now, latest: now, changes: [{ phase: file.phase, elapsed: 0 }] };
  }
  const changes = previous.changes;
  if (changes.at(-1)?.phase === file.phase) return { ...previous, latest: now };
  return {
    ...previous,
    latest: now,
    changes: [...changes.slice(-7), { phase: file.phase, elapsed: (now - previous.start) / 1000 }],
  };
}

export function seconds(value: number) {
  return value > 0 && value < 0.1 ? '<0.1 s' : `${value.toLocaleString(undefined, { maximumFractionDigits: 1 })} s`;
}
