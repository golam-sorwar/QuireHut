import { ref, watch, onBeforeUnmount } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { settings } from '@/lib/store';
import { call } from '@/lib/bridge';

// Concurrent new documents cannot share a recovery file. Reuse an empty slot
// across launches, waiting for the last tab's pending clear before reading.
const blankSlots = new Set<number>();
let queue = Promise.resolve();
// Private, revision-bound checkpoints. Serialize clear and save so a delayed
// response cannot revive an edit the writer already published or discarded.
export function useWordRecovery<T>(
  props: { id: string; file?: OpenedFile },
  snapshot: () => T | null,
  restore: (value: T) => void,
) {
  const available = ref(false),
    issue = ref('');
  let timer: ReturnType<typeof setTimeout> | undefined;
  let previous: T | null = null,
    alive = true,
    epoch = 0;
  let slot = 0;
  if (!props.file) {
    while (blankSlots.has(slot)) slot++;
    blankSlots.add(slot);
  }
  const send = (act: 'read' | 'save' | 'clear', value?: T) =>
    call('runTool', {
      kind: 'words.draft',
      handles: props.file ? [props.file.handle] : [],
      params: { act, slot, ...(value ? { snapshot: value } : {}) },
    });
  function enqueue(act: 'save' | 'clear', value?: T) {
    queue = queue
      .then(async () => {
        if (!settings.keepUnsaved && act === 'save') return;
        const ok = await send(act, value);
        if (alive) issue.value = ok === false ? 'Recovery is off. Save a copy regularly.' : '';
      })
      .catch(() => {
        if (alive)
          issue.value = act === 'save' ? 'Could not save recovery changes. Save a copy.' : 'Could not remove the recovery copy.';
      });
  }
  function reset() {
    clearTimeout(timer);
    timer = undefined;
    previous = null;
    available.value = false;
    epoch++;
  }
  function discard() {
    reset();
    enqueue('clear');
  }
  function resume() {
    if (!previous) return;
    const value = previous;
    reset();
    restore(value);
  }
  watch(
    () => settings.keepUnsaved,
    (enabled) => {
      reset();
      if (!enabled) return;
      const version = epoch;
      queue = queue
        .then(async () => {
          const data = (await send('read')) as T | null;
          if (!alive || version !== epoch || !data) return;
          if (!Array.isArray((data as { blocks?: unknown }).blocks)) throw Error();
          previous = data;
          available.value = true;
        })
        .catch(() => {
          if (alive) issue.value = 'Could not read the recovery copy. Save your changes regularly.';
        });
    },
    { immediate: true },
  );
  function checkpoint() {
    timer = undefined;
    if (!settings.keepUnsaved || available.value) return;
    const data = snapshot();
    if (data) enqueue('save', JSON.parse(JSON.stringify(data)) as T);
  }
  // Every change makes a new list of paragraphs, so there is no need to look into all of them.
  watch(snapshot, (value) => {
    if (!value) {
      clearTimeout(timer);
      timer = undefined;
      return;
    }
    if (!settings.keepUnsaved || available.value || timer !== undefined) return;
    // Throttle rather than debounce so uninterrupted typing is checkpointed.
    timer = setTimeout(checkpoint, 1500);
  });
  onBeforeUnmount(() => {
    alive = false;
    clearTimeout(timer);
    if (!props.file) blankSlots.delete(slot);
  });
  return { available, issue, resume, discard };
}
