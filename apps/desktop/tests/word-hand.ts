import type { DOMWrapper } from '@vue/test-utils';
import { place, selection } from '@/words/selection';

type Line = Pick<DOMWrapper<Element>, 'element' | 'trigger'>;
/** Chooses letters of a paragraph as a person does with the mouse or the keyboard. */
export async function choose(line: Line, from: number, to = from) {
  const el = line.element as HTMLElement;
  if (el.getAttribute('contenteditable') !== 'true') throw new Error('This paragraph can’t be written in.');
  el.focus();
  place(el, from, to);
  await line.trigger('keyup');
}
/** Leaves this text in a paragraph, as the keyboard of a system does. */
export async function write(line: Line, text: string) {
  const el = line.element as HTMLElement;
  if (el.getAttribute('contenteditable') !== 'true') throw new Error('This paragraph can’t be written in.');
  el.focus();
  const pieces = [...el.children].filter((p) => p.tagName !== 'BR');
  if (pieces.length) {
    pieces[0]!.textContent = text;
    for (const p of pieces.slice(1)) p.textContent = '';
  } else el.textContent = text;
  place(el, text.length, text.length);
  await line.trigger('input');
}
export const words = (line: Line) => line.element.textContent;
export const caret = (line: Line) => selection(line.element as HTMLElement, 0)?.from;
