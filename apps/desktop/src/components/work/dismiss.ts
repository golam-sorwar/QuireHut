import { onBeforeUnmount, watch } from 'vue';

/**
 * Closes something that is open when a person presses or moves outside it. Some web views do not give a pressed
 * button the focus, so losing the focus alone says nothing.
 */
export function useDismiss(open: () => boolean, inside: () => (Element | null | undefined)[], close: () => void) {
  const outside = (e: Event) => {
    const target = e.target as Node | null;
    if (target && !inside().some((el) => el?.contains(target))) close();
  };
  const stop = () => {
    document.removeEventListener('pointerdown', outside, true);
    document.removeEventListener('focusin', outside, true);
  };
  watch(open, (now) => {
    stop();
    if (!now) return;
    document.addEventListener('pointerdown', outside, true);
    document.addEventListener('focusin', outside, true);
  });
  onBeforeUnmount(stop);
}
