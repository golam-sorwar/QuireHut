import { nextTick, ref, shallowRef, watch } from 'vue';
import type { WorkAction } from '@/components/work/action';
import type { WordEditor } from './editor';
import { paragraph } from './layout';
import { spliceText } from './runs';
import { caretBox } from './selection';

/** "/" and a few letters insert something without leaving the keyboard. */
export function slashMenu(editor: WordEditor, page: () => HTMLElement | undefined) {
  const { blocks, index, span, replace, focus } = editor;
  const open = shallowRef<{ from: number; to: number; place: ReturnType<typeof caretBox> }>(),
    query = ref('');
  let refused = false,
    seen = blocks.value;
  function look() {
    const b = blocks.value[index.value],
      s = span.value;
    const typed = blocks.value !== seen;
    seen = blocks.value;
    const found =
      paragraph(b) && b.before === undefined && s && s.start === s.end && s.from === s.to
        ? /(?:^|\s)\/(\p{L}{0,20})$/u.exec(b.text.slice(0, s.from))
        : null;
    if (!found) {
      refused = false;
      open.value = undefined;
      return;
    }
    if (refused || (!open.value && !typed)) return;
    query.value = found[1]!;
    const from = s!.from - found[1]!.length - 1,
      to = s!.from;
    void nextTick(() => {
      const el = page()?.querySelector<HTMLElement>('[data-at="' + index.value + '"]');
      if (el && el === document.activeElement) open.value = { from, to, place: caretBox(el, to) };
    });
  }
  watch([blocks, span, index], look, { flush: 'post' });
  function pick(item: WorkAction) {
    const o = open.value,
      b = blocks.value[index.value];
    open.value = undefined;
    if (!o || !b) return;
    replace(index.value, spliceText(b, o.from, o.to, ''));
    focus(index.value, o.from);
    item.run();
  }
  function close() {
    refused = true;
    open.value = undefined;
  }
  return { open, query, pick, close };
}
