import type { WordEditor } from './editor';
import { paragraph } from './layout';
import { cut, spliceText, split } from './runs';

/** Keys that Word users expect in a paragraph. Everything else is left to the browser. */
export function wordKeys(editor: WordEditor, link: () => void) {
  const { blocks, index, span, busy, draft, selected } = editor;
  const { change, replace, undo, focus, capture, current, blocked, listStyle, extend, toggle } = editor;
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
    if (!e.target.hasAttribute('data-at') || !paragraph(selected.value) || !e.target.matches('textarea,[contenteditable=true]'))
      return;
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
      const i = key === 'arrowdown' ? s.end + 1 : s.start - 1;
      if (paragraph(blocks.value[i])) {
        stop();
        extend(i);
      }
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
      const next = cut(blocks.value, s);
      if (!next) return blocked();
      const added = e.key.length === 1 ? e.key : '';
      if (key === 'enter') next.splice(s.start, 1, ...split(next[s.start]!, s.from));
      else if (added) next[s.start] = spliceText(next[s.start]!, s.from, s.from, added);
      change(next);
      focus(key === 'enter' ? s.start + 1 : s.start, key === 'enter' ? 0 : s.from + added.length);
      return;
    }
    if (key === 'enter' && e.shiftKey && b.runs) {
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
      const next = cut(blocks.value, s);
      if (!next || draft.value.trim()) return blocked();
      const halves = split(next[s.start]!, s.from);
      if (!halves[1].text && b.heading) {
        delete halves[1].heading;
        delete halves[1].format;
      }
      next.splice(s.start, 1, ...halves);
      change(next);
      focus(s.start + 1, 0);
      return;
    }
    if ((key === 'home' || key === 'end') && !cmd && !e.shiftKey) {
      stop();
      focus(index.value, key === 'home' ? 0 : b.text.length);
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
    const first = Math.min(s.start, neighbour),
      length = blocks.value[first]!.text.length;
    const next = cut(blocks.value, { start: first, end: first + 1, from: length, to: 0 });
    if (!next || draft.value.trim()) return blocked();
    change(next);
    focus(first, length);
  };
}
