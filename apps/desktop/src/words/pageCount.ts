import { computed, onBeforeUnmount, ref, shallowRef, watch, type Ref, type ShallowRef } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { call } from '@/lib/bridge';
import { useVisible } from '@/lib/shortcuts';
import type { Block, Review } from './review';

/** A document that takes longer than this is counted only when a person asks. */
const PATIENCE = 4000;
/** The number of pages of the PDF, counted again after a pause in writing. */
export function pageCount(
  props: { id: string; file?: OpenedFile },
  loaded: ShallowRef<Review | undefined>,
  blocks: ShallowRef<Block[]>,
  busy: Ref<boolean>,
  paged: Ref<boolean>,
) {
  const visible = useVisible();
  const count = ref<number>(),
    slow = ref(false),
    counted = shallowRef<Block[]>();
  let timer: ReturnType<typeof setTimeout> | undefined,
    running = false,
    alive = true;
  async function measure() {
    clearTimeout(timer);
    if (running || !alive || !loaded.value) return;
    if (!visible.value || paged.value) return;
    if (busy.value) return later();
    running = true;
    const now = blocks.value,
      start = Date.now();
    try {
      const result = (await call('runTool', {
        kind: 'words.pages',
        handles: props.file ? [props.file.handle] : [],
        params: { blocks: now, revision: loaded.value.revision, comments: loaded.value.comments, page: 1 },
      })) as { count?: number };
      if (!alive) return;
      count.value = result?.count;
      counted.value = now;
    } catch {
      // A count is a convenience. Saving tells what is wrong with the document.
      count.value = undefined;
      counted.value = now;
    } finally {
      running = false;
      slow.value = Date.now() - start > PATIENCE;
      if (alive && !paged.value && visible.value && blocks.value !== now && !slow.value) later();
    }
  }
  function later() {
    clearTimeout(timer);
    timer = setTimeout(() => void measure(), 3000);
  }
  watch([blocks, loaded, visible, paged], () => {
    clearTimeout(timer);
    if (paged.value) return;
    if (loaded.value && visible.value && counted.value !== blocks.value && !slow.value) later();
  });
  onBeforeUnmount(() => {
    alive = false;
    clearTimeout(timer);
  });
  return { count, measure, old: computed(() => counted.value !== blocks.value) };
}
