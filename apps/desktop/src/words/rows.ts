import { computed, type Ref } from 'vue';
import type { Block } from './review';

/** A lasting name for every paragraph on screen. With it, a new one in the middle does not draw all that follow again. */
export function rowKeys(blocks: Readonly<Ref<Block[]>>) {
  const names = new WeakMap<Block, number>();
  let last = 0,
    old: Block[] = [],
    keys: number[] = [];
  return computed(() => {
    const now = blocks.value;
    let head = 0,
      tail = 0;
    while (head < now.length && head < old.length && now[head] === old[head]) head++;
    while (tail < now.length - head && tail < old.length - head && now.at(-1 - tail) === old.at(-1 - tail)) tail++;
    // What changed in between takes the names of the ones it replaces, in order.
    const freed = keys.slice(head, old.length - tail);
    const used = new Set([...keys.slice(0, head), ...keys.slice(old.length - tail)]);
    const middle = now.slice(head, now.length - tail);
    const claimed = middle.map((b) => {
      const known = names.get(b);
      if (known === undefined || used.has(known)) return undefined;
      used.add(known);
      return known;
    });
    const free = freed.filter((key) => !used.has(key));
    const named = claimed.map((key) => key ?? free.shift() ?? ++last);
    keys = [...keys.slice(0, head), ...named, ...keys.slice(old.length - tail)];
    now.forEach((b, i) => names.set(b, keys[i]!));
    old = now;
    return keys;
  });
}
