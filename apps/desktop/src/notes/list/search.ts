import type { NoteFile } from '@/bindings/NoteFile';
import type { Fact } from '../notebook';
import { folderOf, inside } from '../organize';
import { today, valid } from '../board/tasks';

export const isDaily = (n: NoteFile) => /^\d{4}-\d{2}-\d{2}$/.test(n.title);
export const unfiled = (n: NoteFile) => !n.tags.length && !isDaily(n);

/** The remaining words go to the notebook as one phrase, just like a search without filters. */
export function searchRule(query: string) {
  const filters: ((n: NoteFile, fact?: Fact) => boolean)[] = [];
  let error = '';
  const operator = /(?:^|\s)(tag|folder|title|is|has|before|after):(?:"([^"]*)"|(\S*))(?=\s|$)/gi;
  const text = query
    .replace(operator, (_, key: string, quoted: string | undefined, bare: string) => {
      const field = key.toLowerCase(),
        value = (quoted ?? bare).trim().toLowerCase();
      if (!value || value.includes('"')) error = `Give ${field}: a value. Use quotes around several words.`;
      else if (field === 'tag')
        filters.push((n) => n.tags.some((t) => !t.startsWith('folder/') && inside(t.toLowerCase(), value)));
      else if (field === 'folder') filters.push((n) => inside(folderOf(n).toLowerCase(), value));
      else if (field === 'title') filters.push((n) => n.title.toLowerCase().includes(value));
      else if (field === 'is') {
        if (value === 'pinned') filters.push((n) => n.pinned);
        else if (value === 'unfiled') filters.push(unfiled);
        else if (value === 'daily') filters.push(isDaily);
        else error = 'Use is:pinned, is:daily or is:unfiled.';
      } else if (field === 'has') {
        if (value === 'task') filters.push((_, f) => !!(f?.open || f?.done));
        else if (value === 'picture') filters.push((_, f) => !!f?.picture);
        else if (value === 'link') filters.push((n) => !!n.links.length);
        else error = 'Use has:task, has:picture or has:link.';
      } else if (!valid(value)) error = 'Use a date in YYYY-MM-DD format.';
      else filters.push((n) => (field === 'before' ? today(new Date(n.modified)) < value : today(new Date(n.modified)) > value));
      return '';
    })
    .trim();
  return { text, filters, error };
}
