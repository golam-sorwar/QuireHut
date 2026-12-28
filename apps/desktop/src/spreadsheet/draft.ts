import { ref, shallowRef, watch, onBeforeUnmount, type Ref } from 'vue';
import { call } from '@/lib/bridge';
import { settings } from '@/lib/store';
import type { SheetView } from './view';
import type { Edit, Editor } from './edit';

// Keep writes serialized. A late save must not recreate a discarded or saved draft.
export function useWorkbookDraft(getView: () => SheetView, editor: Ref<Editor>, active: Ref<boolean>) {
  const recovered = shallowRef<Edit[]>(),
    checking = ref(false),
    recoveryError = ref('');
  let queued = Promise.resolve(),
    timer: ReturnType<typeof setTimeout> | undefined,
    attempted = false;
  const sensitive = /password|passphrase|secret|token|authorization|cookie|api[ _-]?key|private[ _-]?key|bearer\s/i;
  function send(view: SheetView, act: 'read' | 'save' | 'clear', edits?: Edit[]) {
    return call('runTool', {
      kind: 'sheet.draft',
      handles: [view.file!.handle],
      params: { act, sheet: view.sheet.name, ...(edits ? { edits } : {}) },
    });
  }
  function keep(view: SheetView, edits?: Edit[]) {
    clearTimeout(timer);
    timer = undefined;
    if (!edits && !attempted) return;
    attempted = !!edits;
    queued = queued.then(async () => {
      try {
        if ((await send(view, edits ? 'save' : 'clear', edits)) === false) throw Error();
      } catch {
        if (view === getView())
          recoveryError.value = edits
            ? 'Recovery is unavailable. Save a copy regularly.'
            : 'The recovery copy could not be removed.';
      }
    });
  }
  watch(
    [getView, () => settings.keepUnsaved],
    async ([v, enabled], _, onCleanup) => {
      let current = true;
      onCleanup(() => {
        current = false;
        clearTimeout(timer);
        timer = undefined;
      });
      recoveryError.value = '';
      recovered.value = undefined;
      checking.value = false;
      if (!enabled) {
        if (v.file) keep(v);
        return;
      }
      attempted = false;
      if (!v.file || v.table || !/\.(?:xls[xm]|[ct]sv)$/i.test(v.file.name)) return;
      if (v.customReading) {
        recoveryError.value = 'Save a copy regularly. Recovery is off when using custom reading options.';
        return;
      }
      checking.value = true;
      try {
        const answer = (await send(v, 'read')) as { edits?: Edit[] } | null;
        if (current && answer?.edits?.length) {
          attempted = true;
          recovered.value = answer.edits;
        }
      } catch {
        if (current) recoveryError.value = 'Could not check for a recovery copy.';
      } finally {
        if (current) checking.value = false;
      }
    },
    { immediate: true },
  );
  watch(
    () => editor.value.changes(),
    (edits) => {
      const v = getView();
      if (!v.file || v.customReading || !settings.keepUnsaved || recovered.value || checking.value) return;
      if (!edits.length || !editor.value.dirty) {
        keep(v);
        return;
      }
      if (
        v.sheet.rows.find((r) => r.row === v.heading)?.cells.some((c) => sensitive.test(c.text)) ||
        edits.some((x) => sensitive.test(x.value ?? ''))
      ) {
        recoveryError.value = 'Recovery is off for private fields. Save a copy regularly.';
        keep(v);
        return;
      }
      // Throttle instead of debouncing so continuous editing still leaves a checkpoint.
      if (!timer)
        timer = setTimeout(() => {
          timer = undefined;
          if (getView() === v && editor.value.dirty) keep(v, editor.value.changes());
        }, 1000);
    },
  );
  function clear() {
    const v = getView();
    recovered.value = undefined;
    if (v.file) keep(v);
  }
  async function restore() {
    if (!recovered.value || editor.value.pending) return;
    try {
      await editor.value.restore(recovered.value);
      active.value = true;
      recovered.value = undefined;
      recoveryError.value = '';
    } catch {
      recoveryError.value = 'Could not restore these cells safely. Check the original file.';
    }
  }
  onBeforeUnmount(() => {
    clearTimeout(timer);
    if (!recovered.value) clear();
  });
  return { recovered, checking, recoveryError, restore, clear };
}
