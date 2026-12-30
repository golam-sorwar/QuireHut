import { nextTick } from 'vue';
import type { WordEditor } from './editor';
import type { Block } from './review';
import { paragraph } from './layout';
import { cut, spliceText, split } from './runs';
import { letterAt } from './drag';
import { caretBox, lettersBox } from './selection';
import { recount, recounted } from './numbering';

/** The next paragraph in this direction. Tables and pictures have keys of their own. */
function near(blocks: readonly Block[], from: number, step: 1 | -1): number | undefined {
  for (let i = from + step; i >= 0 && i < blocks.length; i += step) if (paragraph(blocks[i])) return i;
}
/** Keys that move the caret end a selection at its beginning or its end. */
const sides: Record<string, -1 | 1 | undefined> = {
  arrowleft: -1,
  arrowup: -1,
  home: -1,
  pageup: -1,
  arrowright: 1,
  arrowdown: 1,
  end: 1,
  pagedown: 1,
};
/** Keys that Word users expect in a paragraph. Everything else is left to the browser. */
export function wordKeys(editor: WordEditor, link: () => void) {
  const { blocks, index, span, busy, draft, selected, message } = editor;
  const { change, replace, undo, focus, capture, current, blocked, untracked, enter, moving, listStyle, extend, toggle } = editor;
  /** Up from the first line and down from the last one lead into the next paragraph, at the same place across. */
  function cross(el: HTMLElement, step: 1 | -1): boolean {
    const box = lettersBox(el),
      caret = caretBox(el),
      line = caret.bottom - caret.top;
    if (step < 0 ? caret.top - box.top > line * 0.8 : box.bottom - caret.bottom > line * 0.8) return false;
    const i = near(blocks.value, index.value, step);
    if (i === undefined) return false;
    focus(i, step < 0 ? undefined : 0);
    void nextTick(() => {
      const to = editor.element(i);
      if (!to || index.value !== i) return;
      const lines = lettersBox(to);
      if (lines.bottom > lines.top)
        focus(i, letterAt(to, caret.left, step < 0 ? lines.bottom - line / 2 - 3 : lines.top + line / 2 + 3));
    });
    return true;
  }
  return function (e: KeyboardEvent) {
    if (e.isComposing || busy.value || !(e.target instanceof HTMLElement)) return;
    const cmd = e.ctrlKey || e.metaKey,
      key = e.key.toLowerCase();
    const stop = () => {
      e.preventDefault();
      e.stopPropagation();
    };
    if (cmd && (key === 'z' || key === 'y') && e.target.closest('[data-at]')) {
      stop();
      undo(e.shiftKey || key === 'y');
      return;
    }
    if (!e.target.hasAttribute('data-at') || !paragraph(selected.value) || !e.target.matches('[contenteditable=true]')) return;
    if (!span.value || span.value.start === span.value.end) capture(e);
    const s = current(),
      b = selected.value,
      multi = s.start !== s.end;
    if (cmd && ['b', 'i', 'u'].includes(key)) {
      stop();
      toggle(key === 'b' ? 'bold' : key === 'i' ? 'italic' : 'underline');
      return;
    }
    if (cmd && key === 'k') {
      stop();
      link();
      return;
    }
    if (cmd && key === 'a' && s.from === 0 && s.to === b.text.length) {
      stop();
      let start = index.value,
        end = start;
      while (start > 0 && paragraph(blocks.value[start - 1])) start--;
      while (paragraph(blocks.value[end + 1])) end++;
      span.value = { start, end, from: 0, to: blocks.value[end]!.text.length };
      return;
    }
    if (e.shiftKey && (key === 'arrowdown' || key === 'arrowup')) {
      const i = moving() + (key === 'arrowdown' ? 1 : -1);
      if (paragraph(blocks.value[i])) {
        stop();
        extend(i);
      }
      return;
    }
    if (cmd && !e.shiftKey && (key === 'home' || key === 'end')) {
      const i = key === 'home' ? near(blocks.value, -1, 1) : near(blocks.value, blocks.value.length, -1);
      if (i === undefined) return;
      stop();
      focus(i, key === 'home' ? 0 : undefined);
      return;
    }
    const side = e.shiftKey ? undefined : sides[key];
    if (multi && side) {
      stop();
      // A comment that is not added yet keeps its paragraph.
      const i = draft.value.trim() ? index.value : side < 0 ? s.start : s.end;
      focus(i, i === s.start ? s.from : i === s.end ? s.to : undefined);
      return;
    }
    if (!cmd && !e.altKey && !e.shiftKey && (key === 'arrowup' || key === 'arrowdown')) {
      const step = key === 'arrowup' ? -1 : 1;
      if (cross(e.target, step)) stop();
      return;
    }
    if (key === 'tab' && b.list) {
      stop();
      listStyle(e.shiftKey ? 'less' : 'deeper');
      return;
    }
    if (multi && key === 'escape') {
      stop();
      focus(index.value);
      return;
    }
    if (multi && !cmd && (key === 'backspace' || key === 'delete' || key === 'enter' || e.key.length === 1)) {
      stop();
      if (untracked()) return;
      const next = cut(blocks.value, s);
      if (!next) return blocked();
      const added = e.key.length === 1 ? e.key : '';
      if (key === 'enter') next.splice(s.start, 1, ...split(next[s.start]!, s.from));
      else if (added) next[s.start] = spliceText(next[s.start]!, s.from, s.from, added);
      const counted = recount(next);
      change(counted.blocks);
      if (counted.captions || counted.sources) message.value = recounted;
      focus(key === 'enter' ? s.start + 1 : s.start, key === 'enter' ? 0 : s.from + added.length);
      return;
    }
    if (key === 'enter' && e.shiftKey) {
      stop();
      replace(s.start, spliceText(b, s.from, s.to, '\n'));
      focus(s.start, s.from + 1);
      return;
    }
    if (key === 'enter' && !e.shiftKey) {
      stop();
      if (b.list && !b.text) {
        listStyle('less');
        return;
      }
      if (draft.value.trim()) return blocked();
      if (s.from === s.to && s.from === b.text.length) return enter(s.start, s.from);
      if (untracked()) return;
      const next = cut(blocks.value, s);
      if (!next) return blocked();
      const halves = split(next[s.start]!, s.from);
      if (!halves[1].text && b.heading) {
        delete halves[1].heading;
        delete halves[1].format;
        delete halves[1].like;
      }
      next.splice(s.start, 1, ...halves);
      change(next);
      focus(s.start + 1, 0);
      return;
    }
    if (s.from !== s.to || e.shiftKey) return;
    const backwards = (key === 'backspace' || key === 'arrowleft') && s.from === 0;
    const forwards = (key === 'delete' || key === 'arrowright') && s.from === b.text.length;
    if (!backwards && !forwards) return;
    const neighbour = backwards ? s.start - 1 : s.start + 1;
    if (!paragraph(blocks.value[neighbour])) return;
    stop();
    if (key.startsWith('arrow')) {
      focus(neighbour, backwards ? undefined : 0);
      return;
    }
    if (untracked()) return;
    const first = Math.min(s.start, neighbour),
      length = blocks.value[first]!.text.length;
    const next = cut(blocks.value, { start: first, end: first + 1, from: length, to: 0 });
    if (!next || draft.value.trim()) return blocked();
    change(next);
    focus(first, length);
  };
}
