/** Remembers the page where a person stopped reading, following the Recent files setting. */
import { ref } from 'vue';
import { call } from '@/lib/bridge';

export const clearedPlaces = ref(0);
/** Counts how often the history was cleared, for open files that still know what was deleted. */
export const clearedHistory = ref(0);
export const legacyChanges = ref(0);

export async function loadLastPlace(handle: string, pageCount: number, keepRecents: boolean): Promise<number | null> {
  if (!handle || !keepRecents || pageCount <= 1) return null;
  try {
    const got = await call('filePlaces', { handle });
    const page = got.lastPage;
    if (typeof page === 'number' && Number.isInteger(page) && page > 0 && page < pageCount) {
      return page;
    }
  } catch {
    // Missing or unreadable reading state falls back cleanly to page 1.
  }
  return null;
}

export async function saveLastPlace(handle: string, page: number, keepRecents: boolean): Promise<void> {
  if (!handle || !keepRecents) return;
  try {
    await call('setLastPlace', page > 0 ? { handle, page } : { handle });
  } catch {
    // Reading position is advisory; ignore transient broker errors.
  }
}

export interface LastPlaceOptions {
  handle: () => string;
  pageCount: () => number;
  currentPage: () => number;
  keepRecents: () => boolean;
  jumpTo: (page: number) => void;
  delayMs?: number;
  noticeMs?: number;
}

export function createLastPlaceTracker(options: LastPlaceOptions) {
  const resumed = ref<number | null>(null);
  const delayMs = options.delayMs ?? 450;
  const noticeMs = options.noticeMs ?? 8000;

  let ready = false;
  let disposed = false;
  let dirty = false;
  let lastSaved: number | null | undefined = undefined;
  let saveTimer: ReturnType<typeof setTimeout> | null = null;
  let noticeTimer: ReturnType<typeof setTimeout> | null = null;

  function clearNoticeTimer() {
    if (noticeTimer !== null) {
      clearTimeout(noticeTimer);
      noticeTimer = null;
    }
  }

  function clearSaveTimer() {
    if (saveTimer !== null) {
      clearTimeout(saveTimer);
      saveTimer = null;
    }
  }

  function dismiss() {
    clearNoticeTimer();
    resumed.value = null;
  }

  async function restore(): Promise<void> {
    if (disposed) return;
    ready = false;
    dirty = false;
    dismiss();
    const page = await loadLastPlace(options.handle(), options.pageCount(), options.keepRecents());
    if (disposed) return;
    ready = true;
    if (page === null || !options.keepRecents()) return;
    lastSaved = page;
    options.jumpTo(page);
    resumed.value = page;
    noticeTimer = setTimeout(() => {
      resumed.value = null;
      noticeTimer = null;
    }, noticeMs);
  }

  async function persist(page: number): Promise<void> {
    if (!options.keepRecents()) return;
    const normalized = page > 0 ? page : null;
    if (normalized === lastSaved) return;
    lastSaved = normalized;
    dirty = false;
    await saveLastPlace(options.handle(), page, true);
  }

  function record(page: number) {
    if (!ready || !options.keepRecents()) return;
    dirty = true;
    clearSaveTimer();
    saveTimer = setTimeout(() => {
      saveTimer = null;
      void persist(page);
    }, delayMs);
  }

  async function backToFirst(): Promise<void> {
    dismiss();
    clearSaveTimer();
    options.jumpTo(0);
    await persist(0);
  }

  async function flush(): Promise<void> {
    clearSaveTimer();
    if (!ready || !dirty || !options.keepRecents()) return;
    await persist(options.currentPage());
  }

  function dispose() {
    disposed = true;
    ready = false;
    clearSaveTimer();
    clearNoticeTimer();
  }

  return {
    resumed,
    restore,
    record,
    backToFirst,
    dismiss,
    flush,
    dispose,
  };
}
