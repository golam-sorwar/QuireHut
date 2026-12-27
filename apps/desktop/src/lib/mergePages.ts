import type { AssembleItem } from '@/bindings/AssembleItem';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Plan } from './tools';

export interface MergePageSlot {
  /** 1-based original page number in the source PDF. */
  page: number;
  included: boolean;
}

interface PageSelectionSummary {
  custom: boolean;
  kept: number;
  total: number;
  omitted: number;
  reordered: boolean;
  buttonLabel: string;
}

export function isExpandablePdf(file: OpenedFile): boolean {
  return Boolean(file.handle && !file.error && file.info?.type === 'pdf' && file.info.pages.length > 0);
}

export function pageCountOf(file: OpenedFile): number {
  if (file.info?.type === 'pdf') return file.info.pages.length;
  if (file.info?.type === 'image' && file.info.format === 'tiff') return Math.max(1, file.info.pageSizes.length);
  return 1;
}

export function defaultSlots(count: number): MergePageSlot[] {
  const n = Math.max(0, Math.floor(count));
  return Array.from({ length: n }, (_, i) => ({ page: i + 1, included: true }));
}

export function slotsForFile(
  file: OpenedFile,
  selections: Readonly<Record<string, MergePageSlot[] | undefined>>,
): MergePageSlot[] {
  const total = pageCountOf(file);
  const existing = selections[file.handle];
  if (existing && existing.length === total) return existing;
  return defaultSlots(total);
}

export function includedPages(slots: readonly MergePageSlot[] | undefined, total: number): number[] {
  const n = Math.max(0, Math.floor(total));
  if (!slots || slots.length !== n) return Array.from({ length: n }, (_, i) => i + 1);
  return slots.filter((s) => s.included && s.page >= 1 && s.page <= n).map((s) => s.page);
}

export function pageSelectionSummary(file: OpenedFile, slots: readonly MergePageSlot[] | undefined): PageSelectionSummary {
  const total = pageCountOf(file);
  if (!slots) return { custom: false, kept: total, total, omitted: 0, reordered: false, buttonLabel: 'Choose pages' };
  const kept = includedPages(slots, total);
  const omitted = Math.max(0, total - kept.length);
  const reordered = kept.some((p, i) => i > 0 && p < kept[i - 1]!);
  const custom = omitted > 0 || reordered;
  let buttonLabel = 'Choose pages';
  if (omitted > 0 && reordered) buttonLabel = `${kept.length} of ${total} · reordered`;
  else if (omitted > 0) buttonLabel = `${kept.length} of ${total} pages`;
  else if (reordered) buttonLabel = 'Reordered';
  return { custom, kept: kept.length, total, omitted, reordered, buttonLabel };
}

export function togglePageSlot(slots: readonly MergePageSlot[], index: number): MergePageSlot[] {
  if (index < 0 || index >= slots.length) return slots.slice();
  return slots.map((s, i) => (i === index ? { ...s, included: !s.included } : s));
}

export function movePageSlot(slots: readonly MergePageSlot[], from: number, to: number): MergePageSlot[] {
  if (from === to || from < 0 || from >= slots.length || to < 0 || to >= slots.length) {
    return slots.slice();
  }
  const next = slots.slice();
  const [moved] = next.splice(from, 1);
  next.splice(to, 0, moved!);
  return next;
}

export function includeAllSlots(slots: readonly MergePageSlot[]): MergePageSlot[] {
  return slots.map((s) => ({ ...s, included: true }));
}

/**
 * Formats an ordered list of 1-based page numbers for `ff_core::pages::parse_sequence`.
 * Preserves exact order while compacting ascending runs into ranges like `1-3`.
 */
export function formatPageSequence(pages: readonly number[], total: number): string {
  if (!pages.length) return '';
  if (pages.length === total && pages.every((p, i) => p === i + 1)) return 'all';
  const parts: string[] = [];
  let i = 0;
  while (i < pages.length) {
    const start = pages[i]!;
    let end = start;
    while (i + 1 < pages.length && pages[i + 1] === end + 1) {
      i++;
      end = pages[i]!;
    }
    parts.push(end > start ? `${start}-${end}` : String(start));
    i++;
  }
  return parts.join(',');
}

export function hasCustomSelections(
  files: readonly OpenedFile[],
  selections: Readonly<Record<string, MergePageSlot[] | undefined>>,
): boolean {
  return files.some((f) => isExpandablePdf(f) && pageSelectionSummary(f, selections[f.handle]).custom);
}

export function expectedMergePages(
  files: readonly OpenedFile[],
  selections: Readonly<Record<string, MergePageSlot[] | undefined>>,
  padToEven = false,
): number {
  let total = 0;
  for (const f of files) {
    const kept = pageSelectionSummary(f, selections[f.handle]).kept;
    if (kept === 0) continue;
    total += kept;
    if (padToEven && total % 2 === 1) total += 1;
  }
  return total;
}

/**
 * Applies per-file page omissions and reordering to the base Merge plan.
 * Returns `basePlan` unchanged when no file has custom page choices.
 */
export function buildMergePlan(
  basePlan: Plan,
  files: readonly OpenedFile[],
  selections: Readonly<Record<string, MergePageSlot[] | undefined>>,
): Plan {
  if (!hasCustomSelections(files, selections)) return basePlan;
  const first = basePlan.steps[0];
  if (first?.op !== 'assemble') return basePlan;

  const items: AssembleItem[] = [];
  for (let input = 0; input < files.length; input++) {
    const f = files[input]!;
    if (isExpandablePdf(f)) {
      const total = pageCountOf(f);
      const kept = includedPages(selections[f.handle], total);
      if (!kept.length) continue;
      items.push({ input, pages: formatPageSequence(kept, total), rotate: 0 });
    } else {
      items.push({ input, pages: 'all', rotate: 0 });
    }
  }
  return {
    ...basePlan,
    steps: [{ ...first, items }, ...basePlan.steps.slice(1)],
  };
}
