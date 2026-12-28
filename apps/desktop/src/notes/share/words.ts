import type { NoteFile } from '@/bindings/NoteFile';
import { nameOf } from '../notebook';

/** The header that other programs write at the top of a file. */
const header = /^---\r?\n(?:[^]*?\n)?---[^\S\n]*(?:\r?\n|$)/;
/** Links between notes mean nothing outside of the notebook, so only their words stay. Code stays as it is. */
function plainLinks(text: string): string {
  let fence = '';
  return text
    .split('\n')
    .map((line) => {
      const mark = /^\s*(`{3,}|~{3,})/.exec(line)?.[1];
      if (mark) {
        if (!fence) fence = mark;
        else if (mark.startsWith(fence)) fence = '';
        return line;
      }
      if (fence) return line;
      return line.replace(/(`+)[^`]+\1|\[\[([^[\]\r\n]{1,240})\]\]/g, (all, code: string | undefined, link: string) => {
        if (code) return all;
        const [name, words] = link.split('|');
        return (words ?? name!).trim();
      });
    })
    .join('\n');
}
const first = (text: string) => /^\s*#[^\S\n]+(.+?)[^\S\n]*#*[^\S\n]*$/m.exec(text.trimStart().split('\n')[0] ?? '')?.[1];
/** One Markdown text of one or several notes. The title stands above each, unless the note begins with it. */
export function together(notes: readonly Pick<NoteFile, 'title' | 'text'>[]): string {
  const parts = notes.map((n) => {
    const own = header.exec(n.text)?.[0] ?? '',
      body = plainLinks(n.text.slice(own.length)).replace(/\r\n/g, '\n').trim(),
      title = nameOf(n);
    const head =
      first(body)?.trim() === title || !n.title.trim() ? '' : '# ' + title.replace(/([\\`*_[\]<>#])/g, '\\$1') + '\n\n';
    return (notes.length === 1 ? own.replace(/\r\n/g, '\n') : '') + head + body;
  });
  return parts.join('\n\n') + '\n';
}
