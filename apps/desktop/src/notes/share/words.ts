import type { NoteFile } from '@/bindings/NoteFile';
import { links } from '../code';
import { nameOf } from '../notebook';

/** The header that other programs write at the top of a file. Words between two lines across the page are none. */
function header(text: string): string {
  const all = /^---\r?\n(?!\s*\n)((?:[^]*?\n)?)---[^\S\n]*(?:\r?\n|$)/.exec(text);
  const lines = all?.[1]!.split('\n').filter((line) => line.trim()) ?? [];
  const known = /^(?:\s+\S|- |#|[^\s:][^:]*:(?:\s|$))/;
  return lines.some((line) => /^[^\s:#-][^:]*:(?:\s|$)/.test(line)) && lines.every((line) => known.test(line)) ? all![0] : '';
}
/** Links between notes mean nothing outside of the notebook, so only their words stay. Code stays as it is. */
function plainLinks(text: string): string {
  const lines = text.split('\n');
  // From the last one on, so that the places before it stay.
  for (const { line, at, words } of [...links(lines)].reverse()) {
    const [name, shown] = words.split('|');
    const s = lines[line]!;
    lines[line] = s.slice(0, at - 2) + (shown ?? name!).trim() + s.slice(at + words.length + 2);
  }
  return lines.join('\n');
}
const first = (text: string) => /^\s*#[^\S\n]+(.+?)[^\S\n]*#*[^\S\n]*$/m.exec(text.trimStart().split('\n')[0] ?? '')?.[1];
/** One Markdown text of one or several notes. The title stands above each, unless the note begins with it. */
export function together(notes: readonly Pick<NoteFile, 'title' | 'text'>[]): string {
  const parts = notes.map((n) => {
    const own = header(n.text),
      body = plainLinks(n.text.slice(own.length)).replace(/\r\n/g, '\n').trim(),
      title = nameOf(n);
    const head =
      first(body)?.trim() === title || !n.title.trim() ? '' : '# ' + title.replace(/([\\`*_[\]<>#])/g, '\\$1') + '\n\n';
    return (notes.length === 1 ? own.replace(/\r\n/g, '\n') : '') + head + body;
  });
  return parts.join('\n\n') + '\n';
}
