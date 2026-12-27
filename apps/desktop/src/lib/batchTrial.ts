/** Pure helpers for trying one file first and filtering batch results. */
import type { JobItem } from '@/bindings/JobItem';
import type { JobRequest } from '@/bindings/JobRequest';
import type { Warning } from '@/bindings/Warning';

export type BatchFilter = 'all' | 'done' | 'notice' | 'failed';
export type ItemCategory = 'done' | 'notice' | 'failed' | 'other';

export function itemWarnings(item: JobItem): Warning[] {
  return item.outputs.flatMap((o) => o.facts.warnings);
}

/** Classifies a batch item into clean success, success with a notice, failure, or still in progress. */
export function itemCategory(item: JobItem): ItemCategory {
  if (item.state === 'failed') return 'failed';
  if (item.state === 'completed') return item.outputs.some((o) => o.facts.warnings.length) ? 'notice' : 'done';
  return 'other';
}

/** Counts batch items across the three result filters. */
export function summarizeBatchItems(items: readonly JobItem[]) {
  let done = 0;
  let notice = 0;
  let failed = 0;
  for (const item of items) {
    const c = itemCategory(item);
    if (c === 'done') done++;
    else if (c === 'notice') notice++;
    else if (c === 'failed') failed++;
  }
  return { total: items.length, done, notice, failed, completed: done + notice };
}

/** Filters indexed batch rows by the chosen result category. */
export function filterBatchItems<T extends { item: JobItem }>(rows: T[], filter: BatchFilter): T[] {
  if (filter === 'all') return rows;
  return rows.filter((r) => itemCategory(r.item) === filter);
}

/** Trial and full run share per-file recipes and exclusions. Only a full run gets a destination. */
export function buildTrialRequest(batch: JobRequest, inside: ReadonlySet<number> = new Set()) {
  const overrides = new Map(batch.exceptions?.map((e) => [e.input, e.steps]));
  const included = batch.inputs.flatMap((_, i) => (inside.has(i) || (overrides.has(i) && !overrides.get(i)?.length) ? [] : [i]));
  const first = included[0];
  if (first === undefined) return null;
  const request: JobRequest = {
    schema: batch.schema,
    inputs: [batch.inputs[first]!],
    steps: overrides.get(first) ?? batch.steps,
    extras: batch.extras,
    pattern: batch.pattern,
    resource: batch.resource,
  };
  return { request, count: included.length };
}

export function trialOutputBytes(item: JobItem): number {
  return item.outputs.reduce((sum, o) => sum + o.facts.bytes, 0);
}

/** Whether a result file can be opened directly inside the application. */
export function canOpenInApp(name: string): boolean {
  return /\.(pdf|jpe?g|png|webp|avif|tiff?|bmp|gif)$/i.test(name);
}
