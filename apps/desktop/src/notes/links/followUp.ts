import type { NoteFile } from '@/bindings/NoteFile';
import { Lines } from '@/lib/markdown/text';
import { blank, readTasks, taskLine, type Task } from '../board/tasks';
import { notebook, type NoteList } from '../notebook';
import { noteTable } from '../sheet';

/** What a follow-up is about. The same words from the same place are the same task, however often a person sends them. */
export interface Source {
  name: string;
  sheet?: string | undefined;
  page?: number | undefined;
}
export interface FollowUp {
  id: string;
  title: string;
}
const utf8 = new TextEncoder();
function half(text: string, seed: bigint) {
  let hash = seed;
  for (const byte of utf8.encode(text)) hash = BigInt.asUintN(64, (hash ^ BigInt(byte)) * 0x100000001b3n);
  return hash.toString(16).padStart(16, '0');
}
/** The id comes from the content, so that a second follow-up finds the first one, also after a restart. */
function idOf(source: Source, words: string[]) {
  const text = JSON.stringify([source.name, source.sheet ?? '', source.page ?? 0, words]);
  const hex = half(text, 0xcbf29ce484222325n) + half('2' + text, 0x84222325cbf29ce4n);
  return [hex.slice(0, 8), hex.slice(8, 12), hex.slice(12, 16), hex.slice(16, 20), hex.slice(20)].join('-');
}
/** Words of a file as the title of a task. A date or a sign in them must not become the date or a rule of the task. */
function titleOf(words: string) {
  const plain = words
    .replace(/[\p{Cc}\s]+/gu, ' ')
    .replace(/(\d{4})-(\d{2})-(\d{2})/g, '$1/$2/$3')
    .replace(/(^|\s)[@!]+(?=\S)/g, '$1')
    .trim();
  const points = Array.from(plain);
  return points.length > 200 ? points.slice(0, 199).join('') + '…' : plain;
}
/** One task for each row of a copied table, or one for other words. The first row can be the names of the columns. */
export function followUps(text: string, source: Source, heading: boolean): FollowUp[] {
  const table = noteTable(new Lines(text), 0, source.name);
  const rows = table ? [...(heading ? [] : [table.headers]), ...table.rows.map((r) => r.cells)] : [[text.trim()]];
  const found = new Map<string, FollowUp>();
  for (const cells of rows) {
    const title = titleOf(cells.filter((c) => c.trim()).join(' · '));
    if (!/[\p{L}\p{N}]/u.test(title)) continue;
    const id = idOf(source, cells);
    found.set(id, { id, title });
  }
  return [...found.values()];
}
/** Whether the first row looks like the names of columns: no number stands in it, but one does below. */
export function hasHeading(text: string) {
  const table = noteTable(new Lines(text), 0, '');
  if (!table?.rows.length) return false;
  const number = (cells: string[]) => cells.some((c) => /^[^\p{L}]*\d/u.test(c));
  return !number(table.headers) && table.rows.some((r) => number(r.cells));
}
export function followLine(item: FollowUp, date: string, time: string, place?: string) {
  const line = taskLine({ ...blank(date), title: item.title, time, taskId: item.id, place });
  const [read] = readTasks({ id: '', title: '', revision: '', text: line });
  if (read?.taskId !== item.id || read.date !== date || read.time !== time)
    throw new Error('These words cannot be used as a task. Choose others.');
  return line;
}
/** Every task with an id in the saved notes. Deleted notes do not count. */
export async function known(list: NoteList) {
  const wanted = list.notes.filter((n) => !list.facts || list.facts[n.id]?.open || list.facts[n.id]?.done).map((n) => n.id);
  const tasks = new Map<string, { task: Task; note: NoteFile }>();
  for (let at = 0; at < wanted.length;) {
    // An answer has a limited size, so it can end before the last note that was asked for.
    const some = await notebook<NoteFile[]>({ act: 'readMany', ids: wanted.slice(at, at + 200) });
    if (!some.length) throw new Error('The notes could not be checked for earlier tasks. Try again.');
    for (const note of some) for (const task of readTasks(note)) if (task.taskId) tasks.set(task.taskId, { task, note });
    at += some.length;
  }
  return tasks;
}
