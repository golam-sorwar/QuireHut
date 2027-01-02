/** Undo history for the image studio: named snapshots and arbitrary jumps between steps. */
import type { Studio } from '@/lib/studio';

export const MAX_HISTORY = 100;
// Keep the live edit even if it is large. Bound retained states by their UTF-16 storage.
export const HISTORY_BYTES = 16 * 1024 * 1024;
function retain(history: HistoryState, next: string) {
  const past = [...history.past, history.current];
  let total = 2 * next.length;
  for (let i = past.length - 1; i >= 0; i--) {
    total += 2 * past[i]!.snapshot.length;
    if (total > HISTORY_BYTES || past.length - i > MAX_HISTORY) return past.slice(i + 1);
  }
  return past;
}

export interface HistoryEntry {
  snapshot: string;
  label: string;
}

export interface HistoryState {
  past: HistoryEntry[];
  current: HistoryEntry;
  /** Stack of undone steps; the last item is the next redo step. */
  future: HistoryEntry[];
}

export interface HistoryStepView {
  index: number;
  label: string;
  state: 'past' | 'current' | 'future';
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** Human-readable name for the change from one studio snapshot to the next. */
export function describeChange(prev: Studio, next: Studio): string {
  if (prev.page !== next.page) return `Page ${next.page + 1}`;
  if (prev.turn !== next.turn) return 'Rotate';
  if (prev.flipH !== next.flipH || prev.flipV !== next.flipV) return 'Flip';
  if (!same(prev.sheet, next.sheet) && (next.sheet !== null || prev.straighten === next.straighten)) {
    return 'Scan clean-up';
  }
  if (prev.straighten !== next.straighten) return 'Straighten';
  if (prev.look !== next.look) return 'Scan clean-up';
  if (!same(prev.cutout, next.cutout)) return 'Cut out';
  if (!same(prev.crop, next.crop)) return 'Crop';
  if (!same(prev.adjust, next.adjust)) return 'Adjustments';
  if (
    !same(prev.hide, next.hide) ||
    !same(prev.shapes, next.shapes) ||
    !same(prev.labels, next.labels) ||
    !same(prev.logo, next.logo) ||
    !same(prev.pictures, next.pictures)
  ) {
    return 'Annotate';
  }
  if (
    !same(prev.size, next.size) ||
    prev.locked !== next.locked ||
    prev.mode !== next.mode ||
    prev.anchor !== next.anchor ||
    prev.upscale !== next.upscale ||
    prev.ppi !== next.ppi
  ) {
    return 'Resize';
  }
  if (prev.format !== next.format || prev.lossless !== next.lossless) return 'Format';
  if (prev.limit !== next.limit) return 'Size limit';
  if (prev.quality !== next.quality) return 'Quality';
  if (prev.policy !== next.policy) return 'Photo details';
  if (prev.background !== next.background) return 'Background colour';
  return 'Edit';
}

export function createHistory(initial: Studio): HistoryState {
  return {
    past: [],
    current: { snapshot: JSON.stringify(initial), label: 'Original' },
    future: [],
  };
}

export function commitHistory(history: HistoryState, next: Studio): { history: HistoryState; changed: boolean } {
  const snapshot = JSON.stringify(next);
  if (snapshot === history.current.snapshot) return { history, changed: false };
  const stepLabel = describeChange(JSON.parse(history.current.snapshot) as Studio, next);
  const past = retain(history, snapshot);
  return {
    history: {
      past,
      current: { snapshot, label: stepLabel },
      future: [],
    },
    changed: true,
  };
}

export function undoHistory(history: HistoryState): { history: HistoryState; snapshot: string | null } {
  if (!history.past.length) return { history, snapshot: null };
  const target = history.past[history.past.length - 1]!;
  return {
    history: {
      past: history.past.slice(0, -1),
      current: target,
      future: [...history.future, history.current],
    },
    snapshot: target.snapshot,
  };
}

export function redoHistory(history: HistoryState): { history: HistoryState; snapshot: string | null } {
  if (!history.future.length) return { history, snapshot: null };
  const target = history.future[history.future.length - 1]!;
  return {
    history: {
      past: [...history.past, history.current],
      current: target,
      future: history.future.slice(0, -1),
    },
    snapshot: target.snapshot,
  };
}

function timeline(history: HistoryState) {
  return [...history.past, history.current, ...history.future.slice().reverse()];
}

export function jumpHistory(history: HistoryState, index: number): { history: HistoryState; snapshot: string | null } {
  const entries = timeline(history);
  if (!Number.isInteger(index) || index < 0 || index >= entries.length || index === history.past.length) {
    return { history, snapshot: null };
  }
  return {
    history: {
      past: entries.slice(0, index),
      current: entries[index]!,
      future: entries.slice(index + 1).reverse(),
    },
    snapshot: entries[index]!.snapshot,
  };
}

export function resetHistory(history: HistoryState, initialSnapshot: string): { history: HistoryState; snapshot: string | null } {
  if (history.current.snapshot === initialSnapshot) return { history, snapshot: null };
  const past = retain(history, initialSnapshot);
  return {
    history: {
      past,
      current: { snapshot: initialSnapshot, label: 'Reset' },
      future: [],
    },
    snapshot: initialSnapshot,
  };
}

export function listHistory(history: HistoryState): HistoryStepView[] {
  const active = history.past.length;
  return timeline(history).map(({ label }, index) => ({
    index,
    label,
    state: index < active ? 'past' : index === active ? 'current' : 'future',
  }));
}
