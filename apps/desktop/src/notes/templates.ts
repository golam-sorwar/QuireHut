import type { NoteFile } from '@/bindings/NoteFile';
import { Lines } from '@/lib/markdown/text';
import { parse } from '@/lib/markdown/inline';
import { today } from './board/tasks';
import { Fence } from './code';
import { front } from './write/shapes';
const meeting = '## Agenda\n\n## Decisions\n\n## Actions\n\n';
/** What a new note can begin with. A note with the tag "template" is offered beside these. */
export const templates = [
  { name: 'Meeting note', title: 'Meeting', text: meeting + '- [ ] ' },
  { name: 'Project plan', title: 'Project plan', text: '## Goal\n\n## Steps\n\n- [ ] ' },
  {
    name: 'Shopping list',
    title: 'Shopping',
    text: '## Fruit and vegetables\n\n- [ ] \n\n## Fridge\n\n- [ ] \n\n## Cupboard\n\n- [ ] \n\n## Household\n\n- [ ] ',
  },
  {
    name: 'Lesson',
    title: 'Lesson',
    text: '## Topic\n\n## New words\n\n| Word | Meaning |\n| --- | --- |\n|  |  |\n\n## Questions\n\n## Homework\n\n- [ ] ',
  },
  {
    name: 'Visit',
    title: 'Visit',
    text: '## Who and where\n\n## What to ask\n\n- [ ] \n\n## What was said\n\n## Next steps\n\n- [ ] ',
  },
] as const;
export const own = (notes: readonly NoteFile[]) => notes.filter((n) => n.tags.includes('template')).slice(0, 12);
/** A new note from one that serves as a template: its ticks are open again, and it is no template itself. */
export function fresh(n: NoteFile, daily?: string) {
  const now = new Date(),
    date = daily ?? today(now),
    time = now.toTimeString().slice(0, 5);
  const title = daily ?? n.title.replaceAll('{{date}}', date).replaceAll('{{time}}', time);
  const lines = new Lines(n.text),
    fence = new Fence();
  let length = 0;
  for (let i = front(lines) + 1; i < lines.count; i++) {
    const line = lines.text[i]!;
    if (fence.code(line)) continue;
    let text = line.replace(/^(\s*(?:[-*+]|\d+[.)])\s+)\[[xX]\]/, '$1[ ]');
    if (line.includes('{{') && line.length <= 20_000) {
      let end = 0,
        out = '';
      for (const leaf of parse(text)) {
        if (leaf.kind !== 'text' || leaf.address || leaf.marks.some((m) => m.look === 'code')) continue;
        const words = leaf.src.replace(/\{\{(date|time|title)\}\}/g, (_, key) =>
          key === 'date' ? date : key === 'time' ? time : title.replace(/[\r\n]+/g, ' '),
        );
        out += text.slice(end, leaf.at) + words;
        end = leaf.at + leaf.src.length;
      }
      text = out + text.slice(end);
    }
    lines.text[i] = text;
    length += text.length;
    // Stop expanding repeated variables as soon as the result is already too large to save.
    if (length > 2 << 20) break;
  }
  return { title, text: lines.all(), tags: n.tags.filter((t) => t !== 'template' && t !== 'daily-template') };
}
/** Copy open checklist lines under Actions, without changing any task in the earlier meeting. */
export function nextMeeting(lines: Lines) {
  const open: string[] = [],
    fence = new Fence();
  let level = 0;
  for (let i = front(lines) + 1; i < lines.count; i++) {
    const line = lines.text[i]!;
    if (fence.code(line)) continue;
    const heading = /^ {0,3}(#{1,6})\s+(.*)/.exec(line);
    if (heading) {
      const depth = heading[1]!.length;
      if (/^actions\s*$/i.test(heading[2]!)) level = depth;
      else if (depth <= level) level = 0;
    } else if (level && /^\s*(?:[-*+]|\d+[.)])\s+\[ \]\s+\S/.test(line)) open.push(line);
  }
  if (!open.length) return;
  const br = lines.ends[0] || '\n';
  return (meeting + open.join('\n')).replaceAll('\n', br);
}
