/** Independent multi-take tray, saving, copying and discarding. */
import { computed, markRaw, onBeforeUnmount, onMounted, reactive, ref } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { call } from '@/lib/bridge';
import type { CaptureStorageStatus, Sink, TakeEntry, TakeStatus } from '@/lib/capture';
import { notify, report } from '@/lib/store';
import { detailsBody, detailsOf, type CaptureMeta } from './library/meta';
import type { CaptureSession } from './session';

export interface SessionTake {
  take: string;
  kind: 'screenshot' | 'recording';
  file: OpenedFile;
  status: TakeStatus;
  createdAt: number;
  width?: number;
  height?: number;
  durationMs?: number;
  bytes?: number;
  label: string;
  bookmarks?: number[];
  copied?: boolean;
  preview?: boolean;
  title?: string;
  tags?: string[];
  favourite?: boolean;
  words?: boolean;
  marksVersion?: number;
}

export interface TakeHooks {
  openInspect(file: OpenedFile, take: string, alreadySaved: boolean): Promise<void> | void;
  openRecording(
    take: string,
    file: OpenedFile,
    saved: boolean,
    details?: { bookmarks?: number[]; durationMs?: number; width?: number; height?: number; label?: string },
  ): void;
  setInspectMode(): void;
  closeTray(): void;
  forgetPicture(take: string): void;
  replacePicture?(take: string, file: OpenedFile): Promise<void> | void;
  markPictureSaved(take: string): void;
  pictureCanvas(take: string): HTMLCanvasElement | null;
}

export function useTakes(sink: Sink, session: CaptureSession, hooks: TakeHooks) {
  const { recorder, rec, running, dropping, recordingSaved } = session;

  const sessionTakes = ref<SessionTake[]>([]);
  const diskTakes = ref<TakeEntry[]>([]);
  const storageStatus = ref<CaptureStorageStatus | null>(null);
  /** Files handed to another tool remain alive until QuireHut closes. */
  const handed = markRaw(new Set<string>());
  const canPreview = computed(() => typeof sink.preview === 'function');
  const previewFailed = reactive(new Set<string>());
  const previewTried = new Set<string>();
  let previewBusy = false;
  let gone = false;

  const unsavedCount = computed(
    () =>
      sessionTakes.value.filter((t) => t.status !== 'saved').length +
      diskTakes.value.filter((d) => d.status !== 'saved' && !sessionTakes.value.some((s) => s.take === d.take)).length,
  );

  const pageVisible = () => typeof document === 'undefined' || document.visibilityState !== 'hidden';

  async function previewTake(take: string): Promise<boolean> {
    if (!sink.preview) return false;
    try {
      await sink.preview(take);
      const disk = diskTakes.value.find((t) => t.take === take);
      if (disk) disk.preview = true;
      const session = sessionTakes.value.find((t) => t.take === take);
      if (session) session.preview = true;
      previewFailed.delete(take);
      return true;
    } catch {
      previewFailed.add(take);
      return false;
    }
  }

  /** Makes missing previews for older takes one at a time, and only while the page is visible. */
  async function fillPreviews() {
    if (!canPreview.value || previewBusy || gone) return;
    previewBusy = true;
    try {
      while (!gone && pageVisible()) {
        const next = diskTakes.value.find(
          (item) =>
            item.preview !== true &&
            !previewTried.has(item.take) &&
            !item.active &&
            !sessionTakes.value.some((t) => t.take === item.take),
        );
        if (!next) break;
        previewTried.add(next.take);
        await previewTake(next.take);
      }
    } finally {
      previewBusy = false;
    }
  }

  const onVisibility = () => {
    if (pageVisible()) void fillPreviews();
  };
  onMounted(() => {
    document.addEventListener('visibilitychange', onVisibility);
    void fillPreviews();
  });
  onBeforeUnmount(() => {
    gone = true;
    clearUndoTimer();
    document.removeEventListener('visibilitychange', onVisibility);
  });

  async function refreshStorage() {
    try {
      if (sink.list) diskTakes.value = await sink.list();
      if (sink.status) storageStatus.value = await sink.status();
    } catch {
      // Storage listing is advisory; never block capture.
    }
    void fillPreviews();
  }

  /** Follows what a small card saved or discarded while the page was open. */
  async function followLibrary() {
    if (sink.list) {
      try {
        const kept = new Map((await sink.list()).map((entry) => [entry.take, entry]));
        for (const item of [...sessionTakes.value]) {
          const entry = kept.get(item.take);
          if (!entry) {
            sessionTakes.value = sessionTakes.value.filter((other) => other.take !== item.take);
            hooks.forgetPicture(item.take);
          } else if (entry.status === 'saved' && item.status !== 'partial') {
            item.status = 'saved';
            hooks.markPictureSaved(item.take);
          }
        }
      } catch {
        // The list is advisory. Nothing is forgotten without it.
      }
    }
    await refreshStorage();
  }

  /** Opens any kept capture, also one this page has not opened before. */
  async function openAny(take: string): Promise<boolean> {
    const open = sessionTakes.value.find((item) => item.take === take);
    if (open) {
      await openTake(open);
      return true;
    }
    await refreshStorage();
    const entry = diskTakes.value.find((item) => item.take === take);
    if (!entry) return false;
    await openRecoveredTake(entry);
    return true;
  }

  function takeItem(take: string): SessionTake | TakeEntry | undefined {
    return sessionTakes.value.find((t) => t.take === take) ?? diskTakes.value.find((t) => t.take === take);
  }

  function takeList(): (SessionTake | TakeEntry)[] {
    const seen = new Set<string>();
    const out: (SessionTake | TakeEntry)[] = [];
    for (const item of [...sessionTakes.value, ...diskTakes.value]) {
      if (seen.has(item.take)) continue;
      seen.add(item.take);
      out.push(item);
    }
    return out;
  }

  function metaOf(take: string | undefined): CaptureMeta {
    return detailsOf(take ? takeItem(take) : undefined);
  }

  function applyDetails(take: string, meta: CaptureMeta) {
    for (const item of [...sessionTakes.value, ...diskTakes.value]) {
      if (item.take !== take) continue;
      item.title = meta.title;
      item.tags = [...meta.tags];
      item.favourite = meta.favourite;
    }
  }

  async function writeDetails(take: string, meta: CaptureMeta) {
    const next = { title: meta.title.trim().slice(0, 200), tags: [...new Set(meta.tags)], favourite: !!meta.favourite };
    applyDetails(take, next);
    if (!sink.note) return;
    try {
      await sink.note(take, 'details', detailsBody(next));
    } catch (e) {
      report(e);
    }
  }

  function setTitle(take: string, value: string) {
    if (!take) return;
    const current = metaOf(take);
    const title = value.trim().slice(0, 200);
    if (current.title === title) return;
    void writeDetails(take, { ...current, title });
  }

  function toggleFavourite(take: string | undefined) {
    if (!take) return;
    const current = metaOf(take);
    void writeDetails(take, { ...current, favourite: !current.favourite });
  }

  function addTag(take: string | undefined, value: string): boolean {
    const tag = value.trim().slice(0, 32);
    if (!take || !tag) return false;
    const current = metaOf(take);
    if (current.tags.includes(tag) || current.tags.length >= 50) return false;
    void writeDetails(take, { ...current, tags: [...current.tags, tag] });
    return true;
  }

  function removeTag(take: string | undefined, tag: string) {
    if (!take) return;
    const current = metaOf(take);
    void writeDetails(take, { ...current, tags: current.tags.filter((item) => item !== tag) });
  }

  function markWords(take: string, has: boolean) {
    for (const item of [...sessionTakes.value, ...diskTakes.value]) {
      if (item.take === take) item.words = has;
    }
  }

  function hasWords(): boolean {
    return takeList().some((item) => item.words === true);
  }

  async function forgetAllWords(): Promise<boolean> {
    for (const item of [...sessionTakes.value, ...diskTakes.value]) item.words = false;
    if (!sink.forgetWords) return true;
    try {
      await sink.forgetWords();
      return true;
    } catch (e) {
      report(e);
      return false;
    }
  }

  function registerTake(entry: SessionTake) {
    if (entry.preview === undefined) entry.preview = true;
    if (entry.words === undefined) entry.words = false;
    if (entry.marksVersion === undefined) entry.marksVersion = 0;
    const idx = sessionTakes.value.findIndex((t) => t.take === entry.take);
    if (idx >= 0) sessionTakes.value[idx] = entry;
    else sessionTakes.value.unshift(entry);
    if (entry.title) void writeDetails(entry.take, { ...detailsOf(entry), title: entry.title });
    void refreshStorage();
  }

  /** Replaces every cached file handle for a screenshot with the freshly rendered marked picture. */
  async function refreshMarkedPicture(take: string, nextMarksVersion?: number): Promise<OpenedFile | null> {
    const session = sessionTakes.value.find((t) => t.take === take);
    const disk = diskTakes.value.find((t) => t.take === take);
    const currentVersion = session?.marksVersion ?? disk?.marksVersion ?? 0;
    const version = typeof nextMarksVersion === 'number' && nextMarksVersion > 0 ? nextMarksVersion : currentVersion + 1;
    if (session) session.marksVersion = version;
    if (disk) disk.marksVersion = version;
    previewFailed.delete(take);

    const oldHandle = session?.file?.handle ?? '';
    if (!sink.picture) {
      if (oldHandle) {
        handed.delete(oldHandle);
        void call('forget', { handles: [oldHandle] }).catch(() => undefined);
      }
      hooks.forgetPicture(take);
      return null;
    }

    try {
      const fresh = await sink.picture(take);
      if (session) {
        session.file = fresh;
        session.preview = true;
      }
      if (disk) disk.preview = true;
      await hooks.replacePicture?.(take, fresh);
      if (oldHandle && oldHandle !== fresh.handle) {
        void call('forget', { handles: [oldHandle] }).catch(() => undefined);
      }
      return fresh;
    } catch (err) {
      // Never retain an old unmarked handle when rendering the marked picture fails.
      if (oldHandle) void call('forget', { handles: [oldHandle] }).catch(() => undefined);
      hooks.forgetPicture(take);
      throw err;
    }
  }

  const savedNotice = (file: OpenedFile) =>
    notify('Saved', file.name, 'info', {
      label: 'Show in folder',
      run: () => void call('revealFile', { handle: file.handle }).catch(report),
    });

  const savingTakes = ref(new Set<string>());
  async function saveTake(take: string | undefined, customName?: string) {
    if (!take || savingTakes.value.has(take)) return;
    savingTakes.value.add(take);
    try {
      const file = await sink.save(take, customName);
      if (!file) return;
      const item = sessionTakes.value.find((t) => t.take === take);
      // Keep partial takes marked partial so unmount never drops preserved recovery segments.
      if (item && item.status !== 'partial') item.status = 'saved';
      if (rec.result?.take === take) recordingSaved.value = true;
      hooks.markPictureSaved(take);
      savedNotice(file);
      void refreshStorage();
    } catch (e) {
      report(e);
    } finally {
      savingTakes.value.delete(take);
    }
  }

  async function copyTake(take: string | undefined, asFile = false) {
    if (!take) return;
    if (sink.copy) {
      try {
        await sink.copy(take, asFile);
        const item = sessionTakes.value.find((t) => t.take === take);
        if (item) item.copied = true;
        notify('Copied', asFile ? 'File copied to the clipboard.' : 'Picture copied to the clipboard.');
        return;
      } catch (err) {
        // Never fall back to the page canvas: it may show an uncovered original when marks failed.
        report(err);
        return;
      }
    }
    const item = takeItem(take);
    if ((item?.marksVersion ?? 0) > 0) {
      notify('Not copied', 'Could not verify the marked picture for copying. Use Save as… instead.', 'error');
      return;
    }
    if (!asFile) {
      const canvas = hooks.pictureCanvas(take);
      if (canvas) {
        try {
          const blob = await new Promise<Blob | null>((ok) => canvas.toBlob(ok, 'image/png'));
          if (blob && 'ClipboardItem' in window && navigator.clipboard?.write) {
            await navigator.clipboard.write([new ClipboardItem({ 'image/png': blob })]);
            notify('Copied', 'Picture copied to the clipboard.');
            return;
          }
        } catch {
          // Handled below.
        }
      }
    }
    notify('Not copied', 'Clipboard access was unavailable. Use Save as… instead.', 'error');
  }

  const discardTarget = ref<string | null>(null);
  const undoOffer = ref<{ take: string; message: string } | null>(null);
  let undoTimer: ReturnType<typeof setTimeout> | undefined;
  const UNDO_MS = 10_000;

  function clearUndoTimer() {
    if (undoTimer !== undefined) {
      clearTimeout(undoTimer);
      undoTimer = undefined;
    }
  }

  async function settleUndo() {
    clearUndoTimer();
    undoOffer.value = null;
    try {
      await sink.purgeDiscarded?.();
    } catch {
      // Removal repeats at the next start.
    }
  }

  /** Finishes an earlier offer before another discard starts. */
  function prepareDiscard(): Promise<void> | void {
    if (undoOffer.value) return settleUndo();
    clearUndoTimer();
  }

  function offerUndo(take: string, message = 'Capture discarded. It will be removed in 10 seconds.') {
    if (!take) return;
    clearUndoTimer();
    undoOffer.value = { take, message };
    undoTimer = setTimeout(() => {
      undoTimer = undefined;
      undoOffer.value = null;
      void sink.purgeDiscarded?.().catch(() => undefined);
    }, UNDO_MS);
  }

  async function undoDiscard() {
    const offer = undoOffer.value;
    if (!offer) return;
    clearUndoTimer();
    undoOffer.value = null;
    if (!sink.restore) return;
    try {
      await sink.restore(offer.take);
    } catch (e) {
      report(e);
    }
    await refreshStorage();
  }

  function askDiscard(take: string) {
    if (!take) return;
    if (running.value && rec.take === take) {
      dropping.value = true;
      return;
    }
    discardTarget.value = take;
  }

  async function discardTake(take: string) {
    if (running.value && rec.take === take) return;
    const pending = prepareDiscard();
    if (pending) await pending;
    const idx = sessionTakes.value.findIndex((t) => t.take === take);
    if (idx >= 0) sessionTakes.value.splice(idx, 1);
    hooks.forgetPicture(take);
    // Only the recorder that owns this id may be reset. Another take is removed by itself.
    if (!running.value && rec.take === take && rec.result?.take === take) {
      if (handed.has(take)) {
        recorder.reset();
      } else {
        await recorder.cancel();
        offerUndo(take, 'Recording discarded. It will be removed in 10 seconds.');
      }
      void refreshStorage();
      return;
    }
    if (rec.result?.take === take && rec.take !== take) rec.result = null;
    if (!handed.has(take)) {
      let dropped = false;
      try {
        await sink.drop(take);
        dropped = true;
      } catch {
        // The capture stays when the native side refuses it.
      }
      if (dropped) offerUndo(take);
    }
    void refreshStorage();
  }

  async function confirmDiscardTarget() {
    const take = discardTarget.value;
    discardTarget.value = null;
    if (!take || (running.value && rec.take === take)) return;
    await discardTake(take);
  }

  async function saveAllUnsaved() {
    const live = running.value ? rec.take : '';
    const seen = new Set<string>();
    const ready: string[] = [];
    let skipped = 0;
    const consider = (take: string, status: string, active?: boolean, lost = 0) => {
      if (!take || take === live || active || status === 'saved' || seen.has(take)) return;
      seen.add(take);
      if (status === 'partial' || status === 'incomplete' || lost > 0) skipped += 1;
      else ready.push(take);
    };
    for (const item of sessionTakes.value) consider(item.take, item.status);
    for (const disk of diskTakes.value) consider(disk.take, disk.status, disk.active, disk.lostSegments?.length ?? 0);
    if (skipped) {
      notify(
        'Some captures need a choice',
        skipped === 1
          ? 'One incomplete capture stays unsaved until you recover it.'
          : `${skipped} incomplete captures stay unsaved until you recover each one.`,
      );
    }
    for (const take of ready) await saveTake(take);
  }

  async function openTake(item: SessionTake) {
    if (item.kind === 'screenshot') {
      let file = item.file;
      if ((item.marksVersion ?? 0) > 0 && sink.picture) {
        try {
          const refreshed = await refreshMarkedPicture(item.take, item.marksVersion);
          if (!refreshed) return;
          file = refreshed;
        } catch (e) {
          report(e);
          return;
        }
      }
      await hooks.openInspect(file, item.take, item.status === 'saved');
      hooks.setInspectMode();
    } else {
      hooks.openRecording(item.take, item.file, item.status === 'saved', item);
    }
    hooks.closeTray();
  }

  async function openRecoveredTake(entry: TakeEntry) {
    if (!sink.recover) return;
    if (entry.active || (running.value && rec.take === entry.take)) {
      notify('Still recording', 'This recording is still in progress.');
      return;
    }
    try {
      const res = await sink.recover(entry.take);
      if (!res.file) return;
      registerTake({
        take: entry.take,
        kind: entry.kind,
        file: res.file,
        status: entry.status,
        createdAt: entry.createdAt * 1000,
        width: entry.width || undefined,
        height: entry.height || undefined,
        durationMs: entry.durationMs || undefined,
        bytes: entry.bytes || undefined,
        label: entry.label || (entry.kind === 'screenshot' ? 'Recovered screenshot' : 'Recovered recording'),
        bookmarks: entry.bookmarks ? [...entry.bookmarks] : undefined,
        title: entry.title,
        tags: entry.tags ? [...entry.tags] : undefined,
        favourite: entry.favourite,
        words: entry.words,
        marksVersion: entry.marksVersion ?? 0,
      });
      if (entry.kind === 'screenshot') {
        await hooks.openInspect(res.file, entry.take, entry.status === 'saved');
        hooks.setInspectMode();
      } else {
        hooks.openRecording(entry.take, res.file, entry.status === 'saved', entry);
      }
      hooks.closeTray();
    } catch (e) {
      report(e);
    }
  }

  return reactive({
    handed,
    sessionTakes,
    diskTakes,
    storageStatus,
    unsavedCount,
    savingTakes,
    discardTarget,
    undoOffer,
    prepareDiscard,
    offerUndo,
    undoDiscard,
    canPreview,
    previewFailed,
    previewTake,
    refreshStorage,
    takeItem,
    takeList,
    metaOf,
    setTitle,
    toggleFavourite,
    addTag,
    removeTag,
    markWords,
    hasWords,
    forgetAllWords,
    registerTake,
    refreshMarkedPicture,
    saveTake,
    copyTake,
    askDiscard,
    discardTake,
    confirmDiscardTarget,
    saveAllUnsaved,
    openTake,
    openRecoveredTake,
    openAny,
    followLibrary,
  });
}

export type CaptureTakes = ReturnType<typeof useTakes>;
