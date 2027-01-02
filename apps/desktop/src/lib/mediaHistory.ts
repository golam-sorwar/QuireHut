import { computed, ref, watch, type Ref } from 'vue';
import type { Values } from './tools';

export const MEDIA_HISTORY_BYTES = 2 * 1024 * 1024;

/** Keep only form data. Neither the media nor decoder state belongs in undo. */
export function mediaHistory(values: Ref<Values>, gesture: () => number = () => 0) {
  const past = ref<string[]>([]);
  const future = ref<string[]>([]);
  let previous = JSON.stringify(values.value);
  let group = '';
  let last = 0;
  let bytes = 0;
  function trim() {
    while (past.value.length && (past.value.length > 100 || bytes > MEDIA_HISTORY_BYTES)) {
      bytes -= 2 * past.value.shift()!.length;
    }
  }
  watch(
    values,
    (current, prior) => {
      const next = JSON.stringify(current);
      if (previous === next) return;
      const before: Values = JSON.parse(previous);
      const changed = Object.keys(current).filter((key) => current[key] !== before[key]);
      const drag = gesture();
      const edit = drag
        ? 'drag-' + drag
        : current === prior &&
            changed.length === 1 &&
            (typeof current[changed[0]!] === 'number' || document.activeElement?.matches('input,textarea'))
          ? changed[0]
          : '';
      const now = performance.now();
      if (!edit || edit !== group || (!drag && now - last > 500)) {
        past.value.push(previous);
        bytes += 2 * previous.length;
        trim();
      }
      group = edit ?? '';
      last = now;
      future.value = [];
      previous = next;
    },
    { deep: true },
  );
  function go(redo: boolean) {
    const next = (redo ? future : past).value.pop();
    if (!next) return;
    if (redo) {
      past.value.push(previous);
      bytes += 2 * previous.length;
      trim();
    } else {
      bytes -= 2 * next.length;
      future.value.push(previous);
    }
    group = '';
    previous = next;
    values.value = JSON.parse(next);
  }
  return {
    undo: () => go(false),
    redo: () => go(true),
    canUndo: computed(() => past.value.length > 0),
    canRedo: computed(() => future.value.length > 0),
  };
}
