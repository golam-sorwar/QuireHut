import { computed, ref, shallowRef, watch } from 'vue';
import { clearedHistory } from '@/editor/lastPlace';
import { call } from '@/lib/bridge';
import { settings } from '@/lib/store';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { readViews, type SavedView } from './views';

/** What is set for this one file on this computer. The file itself has nothing of it. */
export function useKept(file: OpenedFile) {
  const data = shallowRef<Record<string, unknown>>({});
  /** Whether it is there again when the file is opened the next time. */
  const lasting = ref(true);
  let writes: Promise<unknown> = Promise.resolve();
  // Deleted with the history. Otherwise the next change in this open file would write everything back.
  watch(
    [clearedHistory, () => settings.keepRecents],
    ([, keeps], [, kept]) => {
      if (!keeps || kept) data.value = {};
    },
    { flush: 'sync' },
  );
  const send = (act: 'read' | 'save', more = {}) =>
    call('runTool', { kind: 'sheet.kept', handles: [file.handle], params: { act, ...more } });
  /** Done once the settings of the file are there, also when reading them failed. */
  const ready = send('read')
    .then((answer) => {
      const found = answer as { kept?: boolean; data?: unknown } | null;
      lasting.value = !!found?.kept;
      if (found?.data && typeof found.data === 'object') data.value = { ...(found.data as object), ...data.value };
    })
    .catch(() => (lasting.value = false));
  async function set(key: string, value: unknown) {
    await ready;
    const next = { ...data.value };
    if (value === undefined) delete next[key];
    else next[key] = value;
    const before = data.value;
    data.value = next;
    writes = writes.catch(() => {}).then(() => send('save', { data: next }));
    try {
      lasting.value = (await writes) !== false;
    } catch (e) {
      if (data.value === next) data.value = before;
      throw e;
    }
  }
  const all = computed(() => {
    const views = data.value.views;
    return views && typeof views === 'object' ? (views as Record<string, unknown>) : {};
  });
  const viewsOf = (sheet: string): SavedView[] => (Object.hasOwn(all.value, sheet) ? readViews(all.value[sheet]) : []);
  function setViews(sheet: string, list: SavedView[]) {
    const next = Object.fromEntries(Object.entries(all.value).filter(([name]) => name !== sheet));
    if (list.length) next[sheet] = list;
    return set('views', Object.keys(next).length ? next : undefined);
  }
  return { data, lasting, ready, set, viewsOf, setViews };
}
export type Kept = ReturnType<typeof useKept>;
