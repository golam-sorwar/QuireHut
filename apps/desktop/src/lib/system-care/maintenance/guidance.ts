import type { JobSnapshot } from '@/bindings/JobSnapshot';
import type { SystemCareSnapshot } from '../contract';
import { jobLimit, fileLimit } from '../performance/model';
import { bytes, plural } from '@/lib/format';

// The queue exposes measured input bytes. They are never proof of output size or extra workspace.
export function waitingWork(jobs: ReadonlyMap<string, JobSnapshot>) {
  let files = 0,
    sum: number | null = 0,
    seen = 0,
    count = 0,
    limited = false;
  outer: for (const job of jobs.values()) {
    if (++count > jobLimit) {
      limited = true;
      break;
    }
    if (job.state !== 'queued' && job.state !== 'running' && job.state !== 'paused') continue;
    for (const item of job.items) {
      if (++seen > fileLimit) {
        limited = true;
        break outer;
      }
      if ((item.state !== 'queued' && item.state !== 'paused') || item.held) continue;
      files++;
      sum =
        sum !== null &&
        item.inputBytes > 0 &&
        Number.isSafeInteger(item.inputBytes) &&
        Number.isSafeInteger(sum + item.inputBytes)
          ? sum + item.inputBytes
          : null;
    }
  }
  return { files, bytes: limited || !files ? null : sum, limited };
}

// Build from an allowlist of numeric readings. Folder labels, machine names and file details must never enter the text.
export function helpReport(s: SystemCareSnapshot) {
  const valid = (n: number | null): n is number => n !== null && Number.isSafeInteger(n) && n >= 0;
  const space =
    s.scratchMissing || !valid(s.scratchFree) ? 'Free space unknown' : bytes(s.scratchFree) + ' free for temporary work';
  const unfinished = valid(s.unsavedCount) && valid(s.draftCount) ? s.unsavedCount + s.draftCount : null;
  const work = valid(s.activeCount) ? plural(s.activeCount, 'unfinished job') : 'Job count unknown';
  const saved = valid(unfinished) ? (unfinished ? 'There is work to save' : 'No unsaved work reported') : 'Unsaved work unknown';
  const power = s.onBattery === true ? 'On battery' : s.onBattery === false ? 'Power connected' : 'Power source unknown';
  const step = unfinished
    ? 'Save your work in the original app.'
    : s.scratchMissing || !valid(s.scratchFree)
      ? 'Check your storage settings.'
      : s.scratchFree === 0
        ? 'Review space before saving more files.'
        : s.activeCount
          ? 'Check ongoing jobs before closing this window.'
          : 'Check a separate backup before making changes.';
  return { lines: [space, work, saved, power], step };
}
