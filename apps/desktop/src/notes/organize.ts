import type { NoteFile } from '@/bindings/NoteFile';
import { today, shift } from './board/tasks';
import type { Reminder } from '@/bindings/Reminder';
import { localDate } from './dates';

export const folderOf = (n: NoteFile) => n.tags.find((t) => t.startsWith('folder/') && t.length > 7)?.slice(7) ?? '';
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
