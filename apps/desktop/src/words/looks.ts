import { computed, type ShallowRef } from 'vue';
import type { Block, BlockLook, Look, Review } from './review';
import { startsRight } from './layout';

/** What the styles of the file say about each paragraph, also after it got another style or was split off. */
export function styleLooks(loaded: Readonly<ShallowRef<Review | undefined>>) {
  const styles = computed(() => loaded.value?.styles);
  // Words keep their own look when their paragraph is joined to another one.
  const runs = computed(() => Object.assign({}, ...(styles.value?.blocks ?? []).map((b) => b?.runs)) as Record<number, Look>);
  const styled = (level: number): boolean => !!styles.value?.headings?.[level];
  const kept = computed(() => ({ styles: styles.value, known: new WeakMap<Block, BlockLook | undefined>() }));
  /** The same answer for the same block, so a paragraph that did not change is not drawn again. */
  function of(b: Block): BlockLook | undefined {
    const { known } = kept.value;
    if (known.has(b)) return known.get(b);
    const from = b.source ?? b.like;
    const first = from === undefined ? undefined : loaded.value?.blocks[from];
    let look: BlockLook | undefined;
    if (first && first.heading === b.heading) {
      const own = styles.value?.blocks?.[from!] ?? undefined;
      const others = b.runs?.some((r) => r.origin !== undefined && !own?.runs?.[r.origin]);
      look = others ? { ...own, runs: runs.value } : own;
    } else {
      const para = (b.heading && styles.value?.headings?.[b.heading]) || styles.value?.normal;
      look = para ? { para: first ? { ...para, rtl: styles.value?.blocks?.[from!]?.para?.rtl } : para } : undefined;
    }
    // Words that begin from the right side turn a paragraph that did not hold any.
    if (first && startsRight(b.text) && !startsRight(first.text)) look = { ...look, para: { ...look?.para, rtl: true } };
    known.set(b, look);
    return look;
  }
  return { styled, of };
}
