import { nextTick, ref } from 'vue';
import { useDismiss } from '@/components/work/dismiss';

/**
 * Takes the keyboard into the tools that float beside the cursor of a note, and back to the words. The tools hide when
 * the note loses the focus, so they have to know that it went to them.
 */
export function useReach(bar: () => HTMLElement | null | undefined, back: () => void) {
  const inside = ref(false),
    /** Whether a key and not the mouse was used last in the tools. */
    keys = ref(false);
  useDismiss(
    () => inside.value,
    () => [bar()],
    () => (inside.value = false),
  );
  const stops = () => [...(bar()?.querySelectorAll<HTMLElement>('input:not(:disabled), button:not(:disabled)') ?? [])];
  /** Goes to the first tool, or to a named one. */
  async function enter(name?: string) {
    inside.value = keys.value = true;
    await nextTick();
    const all = stops(),
      to = all.find((el) => name && el.getAttribute('aria-label') === name) ?? all[0];
    if (to) to.focus();
    else {
      inside.value = false;
      back();
    }
  }
  /** The tools stand at the end of the page, so Tab goes from the last one back to the words and not out of the window. */
  function tab(e: KeyboardEvent) {
    const all = stops();
    if (document.activeElement !== (e.shiftKey ? all[0] : all.at(-1))) return;
    e.preventDefault();
    back();
  }
  const on = {
    focusin: () => (inside.value = true),
    pointerdown: () => (keys.value = false),
    keydown: (e: KeyboardEvent) => {
      keys.value = true;
      if (e.key === 'Tab') tab(e);
    },
  };
  return { inside, keys, enter, on };
}
