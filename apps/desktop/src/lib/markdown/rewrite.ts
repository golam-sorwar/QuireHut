import { shorterSelection, selectionLimit, type WritingSelection } from '../writing';
import type { Desk } from './desk';
import { put } from './text';
import { paint } from './paint';

/** A selection can be inside code or a link even when it excludes the delimiters. */
function plainRange(desk: Desk, start: number, end: number) {
  const lines = desk.lines;
  const last = lines.line(end - 1);
  for (let i = lines.line(start); i <= last; i++) {
    const line = lines.text[i]!;
    if (desk.moods.of(i) || /^ {4}|^\t/.test(line)) return false;
    let at = lines.start(i);
    for (const [kind, length] of paint(line, '', i === 0).bits) {
      if (at < end && at + length > start && kind !== '' && kind !== 'head') return false;
      at += length;
    }
  }
  return true;
}

/** Rewrites are one normal editor change. Never round-trip the whole document through a text field. */
export function markdownSelection(desk: Desk): WritingSelection | string {
  const { start, end } = desk.selection.value,
    at = desk.version.value;
  if (desk.outside.value) return 'Review the outside changes to this file first.';
  if (desk.extras.value.length || start === end) return 'Select one passage in the source first.';
  if (end - start > selectionLimit) return shorterSelection;
  const text = desk.lines.slice(start, end);
  const plain = plainRange(desk, start, end);
  const canReplace = (replacement: string) => plain && !/[<>`\[\]*_~|]/.test(text + replacement);
  const current = () =>
    !desk.locked &&
    !desk.outside.value &&
    at === desk.version.value &&
    !desk.extras.value.length &&
    start === desk.selection.value.start &&
    end === desk.selection.value.end;
  return {
    text,
    current,
    canReplace,
    replace(replacement: string) {
      if (!current() || !canReplace(replacement)) return false;
      const endings = text.match(/\r\n|\n|\r/g) ?? [];
      let line = 0;
      const updated = replacement.replace(/\r\n|\n|\r/g, () => endings[line++] ?? desk.state.value.lineEnd);
      return desk.edit(put(start, end, updated));
    },
  };
}
