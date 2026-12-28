import type { MdChange } from '@/bindings/MdChange';
import type { MdEdit } from '@/bindings/MdEdit';
import { tick } from '@/lib/markdown/lists';
import { change, moved, type Lines } from '@/lib/markdown/text';
import { lineEnd, nextLine } from '../board/tasks';

/** Ticks tasks in the text of a note, or opens them again. One that repeats gets its next date, as it does on the board. */
export function tickTasks(l: Lines, start: number, end = start, task = (_line: number) => true): MdChange | null {
  const edits: MdEdit[] = [];
  for (const e of tick(l, start, end)?.edits ?? []) {
    const line = l.line(e.range.start),
      from = l.start(line),
      old = l.text[line]!,
      at = e.range.start - from;
    if (!task(line) || (edits.length && e.range.start < edits.at(-1)!.range.end)) continue;
    edits.push(e);
    const next = nextLine(old.slice(0, at) + e.text + old.slice(at + 1)),
      behind = from + old.length;
    // Of several lines some may already be what all of them become.
    if (!next || (old[at] === ' ') === (e.text === ' ')) continue;
    if (e.text !== ' ') edits.push({ range: { start: behind, end: behind }, text: (l.ends[line] || lineEnd(l.all())) + next });
    else if (l.text[line + 1] === next) edits.push({ range: { start: behind, end: l.start(line + 1) + next.length }, text: '' });
  }
  return edits.length ? change(edits, moved(start, edits, false), moved(end, edits, false)) : null;
}
