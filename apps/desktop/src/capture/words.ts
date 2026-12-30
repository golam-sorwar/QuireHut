/** Reads text in pictures one at a time for search, and keeps it beside each take as words.json. */
import { onBeforeUnmount, onMounted, ref, watch } from 'vue';
import type { OcrPage } from '@/bindings/OcrPage';
import { call } from '@/lib/bridge';
import { textOf, type Sink } from '@/lib/capture';
import { settings } from '@/lib/store';
import type { CaptureTakes } from './takes';

/** Plain searchable words from a stored page, an old list of words, or one line of text. */
export function wordsText(value: unknown): string {
  if (typeof value === 'string') return value;
  if (!value || typeof value !== 'object') return '';
  const raw = value as { words?: unknown };
  if (!Array.isArray(raw.words)) return '';
  const list = raw.words;
  const first = list[0];
  if (first && typeof first === 'object' && 'block' in first && 'line' in first) {
    try {
      return textOf(value as OcrPage);
    } catch {
      // A damaged page falls back to its plain words below.
    }
  }
  return list
    .map((word) => {
      if (typeof word === 'string') return word;
      if (word && typeof word === 'object' && typeof (word as { text?: unknown }).text === 'string') {
        return (word as { text: string }).text;
      }
      return '';
    })
    .filter(Boolean)
    .join(' ');
}

export function useTakeWords(sink: Sink, takes: CaptureTakes) {
  const words = ref<Record<string, string>>({});
  const attemptedVersion = new Map<string, number>();
  const versions = new Map<string, number>();
  let busy = false;
  let gone = false;

  function clearWords(take: string): void {
    const next = { ...words.value };
    delete next[take];
    words.value = next;
    versions.set(take, (versions.get(take) ?? 0) + 1);
    takes.markWords(take, false);
  }

  async function readStored(take: string): Promise<string | null> {
    if (!sink.notes) return null;
    try {
      const raw = await sink.notes(take, 'words');
      if (raw === null || raw === undefined) return null;
      return wordsText(raw);
    } catch {
      return null;
    }
  }

  async function recognise(take: string): Promise<void> {
    const item = takes.takeItem(take);
    if (!item || item.kind !== 'screenshot') return;
    const marksVersion = item.marksVersion ?? 0;
    const runToken = versions.get(take) ?? 0;
    let handle = marksVersion === 0 && 'file' in item && item.file ? item.file.handle : '';
    let temporary = '';
    if ((!handle || marksVersion > 0) && sink.picture) {
      try {
        const file = await sink.picture(take);
        handle = file.handle;
        temporary = file.handle;
      } catch {
        return;
      }
    }
    if (!handle) return;
    try {
      const page = await call('recognise', {
        handle,
        page: 0,
        languages: settings.ocrLanguages,
        profile: settings.ocrProfile,
        detect: true,
      });
      if (gone || !settings.capture.searchText) return;
      if ((versions.get(take) ?? 0) !== runToken) return;
      const stamped = { ...page, marksVersion };
      if (sink.note) {
        try {
          await sink.note(take, 'words', stamped);
        } catch {
          // Marks changed while OCR ran; drop the stale words and do not retry this same version in a loop.
          return;
        }
      }
      if ((versions.get(take) ?? 0) !== runToken) return;
      words.value = { ...words.value, [take]: wordsText(page) };
      takes.markWords(take, true);
    } catch {
      // A picture that cannot be read is skipped; capture itself keeps working.
    } finally {
      if (temporary) void call('forget', { handles: [temporary] }).catch(() => undefined);
    }
  }

  async function run(): Promise<void> {
    if (busy || gone) return;
    busy = true;
    try {
      while (!gone && settings.capture.searchText) {
        const next = takes
          .takeList()
          .find(
            (item) =>
              item.kind === 'screenshot' &&
              !('active' in item && item.active) &&
              attemptedVersion.get(item.take) !== (item.marksVersion ?? 0) &&
              words.value[item.take] === undefined &&
              item.take !== '',
          );
        if (!next) break;
        attemptedVersion.set(next.take, next.marksVersion ?? 0);
        if (next.words) {
          const stored = await readStored(next.take);
          if (stored !== null) {
            words.value = { ...words.value, [next.take]: stored };
            continue;
          }
        }
        if (!settings.capture.searchText) break;
        await recognise(next.take);
      }
    } finally {
      busy = false;
    }
  }

  async function forgetAll(): Promise<boolean> {
    const ok = await takes.forgetAllWords();
    words.value = {};
    attemptedVersion.clear();
    return ok;
  }

  watch(
    () => [
      settings.capture.searchText,
      ...takes.sessionTakes.map((item) => `${item.take}:${item.words ? 1 : 0}:${item.marksVersion ?? 0}`),
      ...takes.diskTakes.map((item) => `${item.take}:${item.words ? 1 : 0}:${item.marksVersion ?? 0}`),
    ],
    () => {
      if (settings.capture.searchText) void run();
    },
    { immediate: true },
  );
  onMounted(() => {
    if (settings.capture.searchText) void run();
  });
  onBeforeUnmount(() => {
    gone = true;
  });

  return { words, forgetAll, clearWords };
}
