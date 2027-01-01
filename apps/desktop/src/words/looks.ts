import { computed, type ShallowRef } from 'vue';
import type { Block, BlockLook, Look, Review } from './review';
import { directToLook, startsRight } from './layout';

/** What the styles of the file say about each paragraph, also after it got another style or was split off. */
export function styleLooks(loaded: Readonly<ShallowRef<Review | undefined>>, blocks: Readonly<ShallowRef<Block[]>>) {
  const styles = computed(() => loaded.value?.styles);
  const styling = computed(() => blocks.value[0]?.styling);
  const known = (level: number) => (level ? styles.value?.headings?.[level] : styles.value?.normal);
  /** A changed style shows where the paragraph or its words said nothing else. */
  function restyle(look: Look | undefined, level: number): Look | undefined {
    const changes = styling.value;
    if (!changes) return look;
    const next: Record<string, unknown> = { ...look };
    const put = (from: Look, was?: Look) => {
      for (const [key, value] of Object.entries(from))
        if (next[key] === undefined || next[key] === (was as Record<string, unknown> | undefined)?.[key]) next[key] = value;
    };
    // Headings follow the usual text where they have no setting of their own.
    if (changes[0]) put(directToLook(changes[0]), known(0));
    if (level && changes[level]) {
      const own = directToLook(changes[level]);
      const was = known(level) ?? {};
      put(own, {
        ...was,
        ...Object.fromEntries(Object.keys(own).map((k) => [k, (was as Record<string, unknown>)[k] ?? next[k]])),
      });
    }
    return next;
  }
  // Words keep their own look when their paragraph is joined to another one.
  const runs = computed(() => Object.assign({}, ...(styles.value?.blocks ?? []).map((b) => b?.runs)) as Record<number, Look>);
  const styled = (level: number): boolean => !!known(level) || !!styling.value?.[level];
  const normal = computed(() => restyle(styles.value?.normal, 0));
  const kept = computed(() => ({
    styles: styles.value,
    styling: styling.value,
    known: new WeakMap<Block, BlockLook | undefined>(),
  }));
  /** The same answer for the same block, so a paragraph that did not change is not drawn again. */
  function of(b: Block): BlockLook | undefined {
    const { known: before } = kept.value;
    if (before.has(b)) return before.get(b);
    const from = b.source ?? b.like;
    const first = from === undefined ? undefined : loaded.value?.blocks[from];
    let look: BlockLook | undefined;
    if (first && first.heading === b.heading) {
      const own = styles.value?.blocks?.[from!] ?? undefined;
      const others = b.runs?.some((r) => r.origin !== undefined && !own?.runs?.[r.origin]);
      look = others ? { ...own, runs: runs.value } : own;
    } else {
      const para = (b.heading && known(b.heading)) || styles.value?.normal;
      look = para ? { para: first ? { ...para, rtl: styles.value?.blocks?.[from!]?.para?.rtl } : para } : undefined;
    }
    if (styling.value) {
      const level = b.heading ?? 0;
      look = { ...look, para: restyle(look?.para, level) };
      if (look.runs) look.runs = Object.fromEntries(Object.entries(look.runs).map(([at, r]) => [at, restyle(r, level)!]));
    }
    // Words that begin from the right side turn a paragraph that did not hold any.
    if (first && startsRight(b.text) && !startsRight(first.text)) look = { ...look, para: { ...look?.para, rtl: true } };
    before.set(b, look);
    return look;
  }
  return { styled, of, normal };
}
