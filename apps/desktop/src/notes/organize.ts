import type { NoteFile } from '@/bindings/NoteFile';
import { today, shift, readTasks } from './board/tasks';
import { nameOf, type Fact } from './notebook';
import type { Reminder } from '@/bindings/Reminder';
import { localDate } from './dates';

export const folderOf = (n: NoteFile) => n.tags.find((t) => t.startsWith('folder/') && t.length > 7)?.slice(7) ?? '';
/** Whether a folder is another one or is inside of it. */
export const inside = (folder: string, of: string) => folder === of || folder.startsWith(of + '/');
export const tagged = (n: NoteFile, path: string) => n.tags.some((t) => !t.startsWith('folder/') && inside(t, path));

/** The words of a line without the Markdown signs around them. Links leave their words, pictures leave nothing. */
function plain(line: string): string {
  let out = '',
    rest = line;
  for (let at = rest.indexOf(']('); at >= 0; at = rest.indexOf('](')) {
    const before = rest.slice(0, at),
      open = before.lastIndexOf('['),
      picture = before[open - 1] === '!' && open > 0,
      end = rest.indexOf(')', at);
    out += open < 0 ? before : before.slice(0, picture ? open - 1 : open) + (picture ? '' : before.slice(open + 1));
    rest = end < 0 ? '' : rest.slice(end + 1);
  }
  return (out + rest)
    .replace(/\[\[(?:(?!\]\])[^|])*\|/g, '[[')
    .replace(/\*\*|\[\[|\]\]|~~|==/g, '')
    .replace(/[*`|]/g, ' ')
    .trim()
    .split(/\s+/)
    .join(' ');
}
/** The first line that says more than the title does, without the Markdown signs. The list from the folder follows the
 * same rule in crates/broker/src/notebook/facts.rs. */
export function glance(title: string, text: string): string {
  let first = '';
  for (const line of text.replace(/^---\r?\n(?:[^]*?\n)?---[^\S\n]*(?:\n|$)/, '').split(/\r?\n/)) {
    const words = plain(
      Array.from(
        line
          .trim()
          .replace(/^[#>]+/, '')
          .trimStart()
          .replace(/^[-*+] /, '')
          .replace(/^\[[ xX]\] /, '')
          .slice(0, 400),
      )
        .slice(0, 200)
        .join(''),
    );
    if (!/[\p{L}\p{N}]/u.test(words)) continue;
    const short = Array.from(words).slice(0, 160).join('');
    if (short !== title.trim()) return short;
    first = short;
  }
  return first;
}
/** The title of a note that has none of its own: the first line with words, cut after a word when it is long. */
export function firstLine(text: string): string {
  const line = glance('', text);
  return line.length <= 80
    ? line
    : line
        .slice(0, 81)
        .replace(/\s+\S*$/, '')
        .slice(0, 80);
}
/** What the list says about a note that was just saved, until the folder is read again. */
export function factOf(note: NoteFile): Fact {
  const tasks = readTasks(note),
    done = tasks.filter((t) => t.column === 'Done').length;
  return {
    picture: /\]\((assets\/[0-9a-f]{32}\.(?:png|jpeg|webp))\)/i.exec(note.text)?.[1],
    open: tasks.length - done,
    done,
  };
}
export const orders = ['Last changed', 'Title', 'Folder'] as const;
export type Order = (typeof orders)[number];
export function ordered(notes: readonly NoteFile[], by: Order): NoteFile[] {
  const list = [...notes];
  if (by === 'Last changed') return list;
  const { compare } = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });
  const names = new Map(list.map((n) => [n, (by === 'Folder' ? folderOf(n) : '') + '\n' + nameOf(n)]));
  return list.sort((a, b) => compare(names.get(a)!, names.get(b)!));
}
/** The heading a note stands under in the list. */
export function groupOf(note: NoteFile, by: Order, now = today()): string {
  if (by === 'Folder') return folderOf(note) || 'No folder';
  if (by === 'Title') return '';
  const day = today(new Date(note.modified));
  if (day >= now) return 'Today';
  if (day === shift(now, -1)) return 'Yesterday';
  if (day > shift(now, -7)) return 'Last 7 days';
  if (day > shift(now, -30)) return 'Last 30 days';
  return new Date(day).toLocaleDateString(undefined, { timeZone: 'UTC', month: 'long', year: 'numeric' });
}
function branches(all: ReadonlyMap<string, number>) {
  const { compare } = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });
  return [...all]
    .map(([path, count]) => ({ path, count, name: path.split('/').at(-1) || path, depth: path.split('/').length - 1 }))
    .sort((a, b) => {
      const [x, y] = [a.path.split('/'), b.path.split('/')];
      const at = x.findIndex((part, i) => part !== y[i]);
      return at < 0 ? -1 : y[at] === undefined ? 1 : compare(x[at]!, y[at]) || (x[at]! < y[at] ? -1 : 1);
    });
}
function* parents(name: string) {
  // An imported name can contain thousands of slashes. Keep the full name, but limit the extra rows.
  for (let i = name.indexOf('/'), depth = 0; i !== -1 && depth < 16; i = name.indexOf('/', i + 1), depth++)
    if (i) yield name.slice(0, i);
  if (name) yield name;
}
/** Folders with those inside of them right below, also when no note is in the outer one itself. */
export function treeOf(folders: ReadonlyMap<string, number>) {
  const all = new Map<string, number>();
  for (const [name, count] of folders) for (const at of parents(name)) all.set(at, (all.get(at) ?? 0) + count);
  return branches(all);
}
/** A note may have several tags in one branch, but counts only once towards the parent. */
export function tagTree(notes: NoteFile[]) {
  const all = new Map<string, number>();
  for (const note of notes) {
    const seen = new Set<string>();
    for (const tag of note.tags) if (!tag.startsWith('folder/')) for (const path of parents(tag)) seen.add(path);
    for (const path of seen) all.set(path, (all.get(path) ?? 0) + 1);
  }
  return branches(all);
}
export function groupsOf(notes: NoteFile[]) {
  const tags = new Map<string, number>(),
    folders = new Map<string, number>();
  const count = (m: Map<string, number>, k: string) => m.set(k, (m.get(k) ?? 0) + 1);
  for (const note of notes) {
    const folder = folderOf(note);
    if (folder) count(folders, folder);
    for (const tag of note.tags) if (tag !== 'folder/' + folder) count(tags, tag);
  }
  return { folders, tags };
}
export function relative(date: string, now = today()) {
  if (date === now) return 'Today';
  if (date === shift(now, 1)) return 'Tomorrow';
  if (date === shift(now, -1)) return 'Yesterday';
  const value = new Date(date);
  return Number.isFinite(value.valueOf())
    ? value.toLocaleDateString(undefined, {
        timeZone: 'UTC',
        day: 'numeric',
        month: 'short',
        year: date.slice(0, 4) === now.slice(0, 4) ? undefined : 'numeric',
      })
    : date;
}
export function reminderLabel(r: Reminder) {
  const now = localDate(Date.now(), r.zone);
  if (r.laterUntil != null) {
    const time = new Date(r.laterUntil).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit', timeZone: r.zone });
    return relative(localDate(r.laterUntil, r.zone), now) + ' ' + time;
  }
  return relative(r.date, now) + ' ' + (r.time || '09:00');
}
