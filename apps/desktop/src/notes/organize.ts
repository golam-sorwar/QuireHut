import type { NoteFile } from '@/bindings/NoteFile';
import { today, shift } from './board/tasks';
import type { Reminder } from '@/bindings/Reminder';
import { localDate } from './dates';

export const folderOf = (n: NoteFile) => n.tags.find((t) => t.startsWith('folder/') && t.length > 7)?.slice(7) ?? '';
/** The first line that says more than the title does, without the Markdown signs. The list from the folder follows the
 * same rule in crates/broker/src/notebook.rs. */
export function glance(title: string, text: string): string {
  let first = '';
  for (const line of text.split(/\r?\n/)) {
    const words = Array.from(
      line
        .trim()
        .replace(/^[#>]+/, '')
        .trimStart()
        .replace(/^[-*+] /, '')
        .replace(/^\[[ xX]\] /, '')
        .slice(0, 400),
    )
      .slice(0, 200)
      .join('')
      .replace(/\*\*|\[\[|\]\]/g, '')
      .replace(/[*`|]/g, ' ')
      .trim()
      .split(/\s+/)
      .join(' ');
    if (!/[\p{L}\p{N}]/u.test(words)) continue;
    const short = Array.from(words).slice(0, 160).join('');
    if (short !== title.trim()) return short;
    first = short;
  }
  return first;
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
