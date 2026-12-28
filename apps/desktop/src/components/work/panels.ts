import { computed, onBeforeUnmount, onMounted, ref, type Ref } from 'vue';

const read = (key: string): Record<string, unknown> => {
  try {
    return JSON.parse(localStorage.getItem(key) ?? '{}') ?? {};
  } catch {
    return {};
  }
};
const write = (key: string, part: Record<string, unknown>) => {
  try {
    localStorage.setItem(key, JSON.stringify({ ...read(key), ...part }));
  } catch {
    /* A full or closed store only means that the layout starts afresh next time. */
  }
};
const store = 'quirehut-studio-layout';

/** A size or choice of the layout that is kept for the next time. It never holds names or content. */
export function remembered<T extends number | boolean | string>(name: string, first: T): Ref<T> {
  const saved = read(store)[name];
  const value = ref(typeof saved === typeof first ? saved : first) as Ref<T>;
  return computed({
    get: () => value.value,
    set: (next) => write(store, { [name]: (value.value = next) }),
  });
}

/** Below this width at most one panel is open beside the content. */
export const oneOnly = 1200;

/**
 * The panels of a studio. Opening one in a narrow window closes the others, and making the window narrow leaves
 * the one that was opened last.
 */
export function usePanels<Name extends string>(studio: string, names: readonly Name[], width = () => window.innerWidth) {
  const order: Name[] = [];
  const state = Object.fromEntries(names.map((n) => [n, remembered(studio + '.' + n, false)])) as Record<Name, Ref<boolean>>;
  const shown = Object.fromEntries(names.map((n) => [n, ref(state[n].value)])) as Record<Name, Ref<boolean>>;
  for (const n of names) if (state[n].value) order.push(n);
  /** `keep` is false when the studio opens a panel by itself. The person's own choice stays for the next file. */
  function set(name: Name, on: boolean, keep = true) {
    const at = order.indexOf(name);
    if (at >= 0) order.splice(at, 1);
    if (on) order.push(name);
    if (keep) state[name].value = on;
    shown[name].value = on;
    settle();
  }
  function settle() {
    if (width() >= oneOnly) return;
    for (const n of order.splice(0, Math.max(0, order.length - 1))) shown[n].value = false;
  }
  onMounted(() => {
    settle();
    window.addEventListener('resize', settle);
  });
  onBeforeUnmount(() => window.removeEventListener('resize', settle));
  return { state: shown, set, toggle: (name: Name) => set(name, !shown[name].value) };
}
