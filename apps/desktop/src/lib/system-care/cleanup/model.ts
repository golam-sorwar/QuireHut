import type { SystemCareSnapshot } from '../contract';

type Observation = Pick<
  SystemCareSnapshot,
  'temporaryBytes' | 'recoveryCount' | 'captureCount' | 'unsavedCount' | 'draftCount' | 'activeCount' | 'scratchMissing'
>;

/** The workspace total includes unsaved results. It cannot establish the disposable portion. */
export function reviewTemporaryWork(snapshot: Observation) {
  const { temporaryBytes, recoveryCount, captureCount, unsavedCount, activeCount, scratchMissing } = snapshot;
  return {
    partial: scratchMissing || [temporaryBytes, recoveryCount, captureCount].includes(null),
    workspace: temporaryBytes,
    workspaceReason:
      temporaryBytes === null
        ? 'QuireHut could not measure temporary work. Review again when the workspace is available.'
        : temporaryBytes === 0
          ? 'No temporary data was reported in this workspace.'
          : 'Previews and unsaved results can share this space. Save any results you need before closing QuireHut.',
    counts: [
      { label: 'Unsaved documents', value: unsavedCount },
      { label: 'Results waiting to be saved', value: snapshot.draftCount },
      { label: 'Unfinished work items', value: activeCount },
      { label: 'Recovery markers', value: recoveryCount },
      { label: 'Capture folders', value: captureCount },
    ],
  };
}

// A receipt must refer to the current session, object and containing directory.
// File names, age and the location of a cache are never evidence.
interface Identity {
  session: string;
  object: string;
  parent: string;
}
type Dependency = 'preview' | 'print' | 'recovery' | 'draft' | 'capture' | 'sync' | 'offline' | 'partial';
interface Rebuild {
  bytes: number;
  start: number;
  end: number;
}
export interface TemporaryItem {
  current: Identity;
  receipt: Identity | null;
  scope: 'scratch' | 'outside' | 'redirected';
  finished: boolean;
  verifiedResult: boolean;
  dependencies: readonly Dependency[] | null;
  /** Any complete set of currently available originals can recreate this item. */
  sourceSets: readonly (readonly string[])[];
  rebuild: Rebuild | null;
}

function reason(item: TemporaryItem, selected: ReadonlySet<string>, session: string) {
  const { current, receipt, dependencies } = item;
  if (item.scope !== 'scratch') return 'outside-scope';
  if (!receipt) return 'ownership-unknown';
  if (
    !session ||
    current.session !== session ||
    receipt.session !== session ||
    !current.object ||
    !current.parent ||
    receipt.object !== current.object ||
    receipt.parent !== current.parent
  )
    return 'identity-changed';
  if (dependencies === null) return 'dependencies-unknown';
  if (dependencies.length) return 'still-needed';
  if (!item.finished || !item.verifiedResult) return 'result-unverified';
  const sets = item.sourceSets.filter((set) => set.length && set.every(Boolean));
  if (!sets.length) return 'original-unavailable';
  if (!sets.some((set) => set.every((ref) => !selected.has(ref)))) return 'last-source-selected';
  return 'eligible';
}

/** Evaluate all proposed removals together. Only the broker can supply the per-object
 * evidence this requires. The current workspace observation contains totals only. */
export function reviewSelection(items: readonly TemporaryItem[], session: string) {
  const selected = new Set(items.map((item) => item.current.object));
  const results = items.map((item) => {
    const status = reason(item, selected, session);
    return {
      ref: item.current.object,
      status,
      uncertain: status === 'ownership-unknown' || status === 'dependencies-unknown' || status === 'identity-changed',
      dependencies: item.dependencies,
    };
  });
  const blocked = new Set(results.filter(({ status }) => status !== 'eligible').map(({ ref }) => ref));
  const storage = new Map<string, Rebuild | null>();
  for (const item of items) {
    const key = item.current.object;
    if (blocked.has(key)) continue;
    const previous = storage.get(key);
    const next = item.rebuild;
    // Conflicting estimates are unknown, never added or silently treated as zero.
    const conflict =
      previous !== undefined &&
      (previous?.bytes !== next?.bytes || previous?.start !== next?.start || previous?.end !== next?.end);
    storage.set(key, conflict ? null : next);
  }
  return {
    results: results.map((item) =>
      item.status === 'eligible' && blocked.has(item.ref)
        ? { ...item, status: 'conflicting-evidence' as const, uncertain: true }
        : item,
    ),
    storage,
  };
}
