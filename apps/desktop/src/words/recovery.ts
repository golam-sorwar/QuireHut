import { computed, ref, shallowRef, watch, onBeforeUnmount } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { settings } from '@/lib/store';
import { call } from '@/lib/bridge';

// Concurrent new documents cannot share a recovery file. Reuse an empty slot
// across launches, waiting for the last tab's pending clear before reading.
const blankSlots = new Set<number>();
// Two tabs can edit the same file revision. Only its last writer can clear it on Undo.
const writers = new Map<string, symbol>();
let queue = Promise.resolve();
// Private, revision-bound checkpoints. Serialize clear and save so a delayed
// response cannot revive an edit the writer already published or discarded.
export function useWordRecovery<T>(
  props: { id: string; file?: OpenedFile },
  snapshot: () => T | null,
  restore: (value: T) => void,
) {
  // Only null means the read or the decision is complete. An unread copy must not be replaced.
  const previous = shallowRef<T | null>(),
    available = computed(() => !!previous.value),
    issue = ref('');
  let timer: ReturnType<typeof setTimeout> | undefined;
  let alive = true,
    epoch = 0;
  let slot = 0;
  if (!props.file) {
    while (blankSlots.has(slot)) slot++;
    blankSlots.add(slot);
  }
  const key = props.file?.revision ?? `blank:${slot}`,
    session = Symbol();
  const send = (act: 'read' | 'save' | 'clear', value?: T) =>
    call('runTool', {
      kind: 'words.draft',
      handles: props.file ? [props.file.handle] : [],
      params: { act, slot, ...(value ? { snapshot: value } : {}) },
    });
  function enqueue(act: 'save' | 'clear' | 'undo', value?: T) {
    const version = epoch;
    queue = queue
      .then(async () => {
        // A slow read can reveal a pending decision, and a slow save can change ownership.
        if (act !== 'clear' && (!settings.keepUnsaved || previous.value !== null || version !== epoch)) return;
        if (act === 'undo' && writers.get(key) !== session) return;
        const ok = await send(act === 'undo' ? 'clear' : act, value);
        if (ok === true) {
          if (act === 'save') writers.set(key, session);
          else writers.delete(key);
        }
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
    previous.value = null;
    epoch++;
  }
  function discard() {
    reset();
    enqueue('clear');
  }
  function resume() {
    const value = previous.value;
    if (!value) return;
    reset();
    restore(value);
  }
  watch(
    () => settings.keepUnsaved,
    (enabled) => {
      reset();
      if (!enabled) return;
      previous.value = undefined;
      const version = epoch;
      queue = queue
        .then(async () => {
          const data = (await send('read')) as T | null;
          if (!alive || version !== epoch) return;
          if (data && !Array.isArray((data as { blocks?: unknown }).blocks)) throw Error();
          // Undo can remove a recovered edit even before the next checkpoint.
          // The pending decision still blocks automatic writes and clears.
          if (data) writers.set(key, session);
          else writers.delete(key);
          previous.value = data ?? null;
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
  watch(snapshot, (value, before) => {
    if (!value) {
      clearTimeout(timer);
      timer = undefined;
      if (before && settings.keepUnsaved && !available.value) enqueue('undo');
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
    queue = queue.then(() => {
      if (writers.get(key) === session) writers.delete(key);
    });
  });
  return { available, previous, issue, resume, discard };
}
