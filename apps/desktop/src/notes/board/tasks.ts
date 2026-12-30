import type { NoteFile } from '@/bindings/NoteFile';
import type { RepeatRule } from '@/bindings/RepeatRule';
import { item } from '@/lib/markdown/lists';
import { Fence, spans } from '../code';
import { custom, following, marker, readRhythm, repeatMarker, shift, today, valid, type Rhythm } from './repeats';
export { following, shift, today, valid };

export const columns = ['To do', 'Doing', 'Done'] as const;
export type Column = (typeof columns)[number];
export type Priority = 'low' | 'normal' | 'high';
export interface Entry extends Rhythm {
  /** A visible marker for the reminder, shared by successive occurrences of a series. */
  taskId?: string;
  /** The other task's id. An empty string means the reference needs review. */
  after?: string;
  calendarUid?: string;
  /** The key of a linked place in the same note, which this task alone opens. */
  place?: string;
  title: string;
  time: string;
  priority: Priority;
  column: Column;
}
export interface Task extends Entry {
  key: string;
  note: string;
  source: string;
  revision: string;
  line: string;
  offset: number;
  end: number;
  depth: number;
  total: number;
  completed: number;
  anchor: number;
  tags?: string[];
}
/** Keep tags in the title, including when an edit or a repeat rebuilds the line. */
export function taskTags(title: string) {
  if (!title.includes('#')) return;
  const code = spans(title);
  let i = 0;
  const tags: string[] = [];
  for (const match of title.matchAll(/(?<!\S)#[\p{L}\p{N}_][\p{L}\p{M}\p{N}_/-]*(?=$|[\s.,;:!?])/gu)) {
    while (code[i] && code[i]![1] <= match.index) i++;
    if (!code[i] || match.index < code[i]![0]) tags.push(match[0]);
  }
  return tags;
}
export const blank = (date = '', column: Column = 'To do'): Entry => ({
  title: '',
  date,
  time: '',
  priority: 'normal',
  repeat: 'once',
  column,
});
export function taskLine(item: Entry, anchor = item.anchor ?? 0) {
  if (!item.title.trim() || /[\r\n]/.test(item.title)) throw new Error('Write the task on one line.');
  if (identity.test(item.title) || calendar.test(item.title)) throw new Error('Leave the task id out of the title.');
  if (reference(item.title).after !== undefined) throw new Error('Choose Waiting on instead of typing a link in the title.');
  if (item.after !== undefined && !uuid.test(item.after)) throw new Error('Review the waiting link in the note.');
  if (item.place !== undefined && !uuid.test(item.place)) throw new Error('Choose a linked place from the note for this task.');
  if (item.date && !valid(item.date)) throw new Error('Choose a valid date.');
  if (item.time && !/^(?:[01]\d|2[0-3]):[0-5]\d$/.test(item.time)) throw new Error('Choose a valid time.');
  if ((item.time || item.repeat !== 'once') && !item.date) throw new Error('Choose a date for this task.');
  if (custom(item) && (repeat.test(item.title) || marker.test(item.title)))
    throw new Error('Leave repeat markers out of the task title.');
  return [
    item.column === 'Done' ? '- [x]' : '- [ ]',
    item.title.trim(),
    item.after && '@after:' + item.after,
    item.date,
    item.time,
    item.priority !== 'normal' && '!' + item.priority,
    item.column === 'Doing' && '@doing',
    repeatMarker(item, anchor),
    item.taskId && '@id:' + item.taskId,
    item.calendarUid && '@uid:' + item.calendarUid,
    item.place && '@at:' + item.place,
  ]
    .filter(Boolean)
    .join(' ');
}

const check = /^(\s*(?:[-*+]|\d+[.)])\s+)\[([ xX])\]\s+(.+)$/;
const when = /(?:^|\s)(?:📅\s*)?(\d{4}-\d{2}-\d{2})(?:[ T]((?:[01]\d|2[0-3]):[0-5]\d))?(?=\s|$)/;
const repeat = /(?:^|\s)@(daily|weekdays|weekly|monthly)(?::([12]?\d|3[01]))?(?=\s|$)/;
const priority = /(?:^|\s)!(high|low)(?=\s|$)/;
const doing = /(?:^|\s)@doing(?=\s|$)/;
const idPattern = '[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}';
const uuid = new RegExp('^' + idPattern + '$');
const identity = new RegExp('(?:^|\\s)@id:(' + idPattern + ')(?=\\s|$)');
const calendar = /(?:^|\s)@uid:([a-zA-Z0-9._@+-]{1,255})(?=\s|$)/;
/** The key of a linked place in the note, written on the task line that opens it. */
const placeMark = new RegExp('(?:^|\\s)@at:(' + idPattern + ')(?=\\s|$)');
/** A reference can never supply the identity of the line it stands on. Keep inline examples literal. */
export function reference(text: string) {
  if (!text.includes('@after:')) return { text, after: undefined };
  const code = spans(text);
  let i = 0,
    after: string | undefined;
  const rest = text.replace(/(?:^|\s)@after:(\S*)/g, (token, id: string, at: number) => {
    while (code[i] && code[i]![1] <= at) i++;
    if (code[i] && at >= code[i]![0]) return token;
    after = after === undefined && uuid.test(id) ? id : '';
    return '';
  });
  return { text: rest, after };
}
/** Only the first marker is removed from the title. Any others make the identity ambiguous. */
export function extraCalendarIds(task: Task) {
  return task.calendarUid && task.title.includes('@uid:')
    ? Array.from(task.title.matchAll(new RegExp(calendar, 'g')), (match) => match[1]!)
    : [];
}
export function readTasks(note: Pick<NoteFile, 'id' | 'title' | 'text' | 'revision'>) {
  const result: Task[] = [];
  const stack: { indent: number; task: Task }[] = [];
  const fence = new Fence();
  for (const row of note.text.matchAll(/[^\n\r]+/g)) {
    const line = row[0];
    if (fence.holds(line)) continue;
    const match = check.exec(line);
    if (!match) continue;
    const { text, after } = reference(match[3]!);
    const date = when.exec(text),
      due = date && valid(date[1]!) ? date : null;
    const extended = marker.test(text);
    const rule = extended ? null : repeat.exec(text);
    const rhythm =
      extended && due && !repeat.test(text) && !marker.test(text.replace(marker, '')) ? readRhythm(text, due[1]!) : undefined;
    const plain = (due ? text.replace(when, '') : text).replace(doing, '').replace(priority, '');
    const words = rule ? plain.replace(repeat, '') : rhythm ? plain.replace(marker, '') : plain;
    const id = identity.exec(words)?.[1];
    const taskId = id && !identity.test(words.replace(identity, '')) ? id : undefined;
    const calendarUid = calendar.exec(words)?.[1];
    const at = placeMark.exec(words)?.[1];
    const place = at && !placeMark.test(words.replace(placeMark, '')) ? at : undefined;
    const title = (taskId ? words.replace(identity, '') : words).replace(calendar, '').replace(placeMark, '').trim();
    const indent = line.search(/\S/);
    while (stack.length && stack.at(-1)!.indent >= indent) stack.pop();
    const column = match[2] !== ' ' ? 'Done' : doing.test(text) ? 'Doing' : 'To do';
    const offset = row.index;
    const task: Task = {
      taskId,
      after,
      calendarUid,
      place,
      key: note.id + '-' + offset,
      note: note.id,
      source: note.title.trim() || 'Untitled',
      revision: note.revision,
      line,
      offset,
      end: offset + line.length,
      depth: stack.length,
      total: 0,
      completed: 0,
      title: title || 'Untitled task',
      tags: taskTags(title),
      date: due?.[1] ?? '',
      time: due?.[2] ?? '',
      column,
      priority: (priority.exec(text)?.[1] as Priority) || 'normal',
      repeat: due && rule ? (rule[1] as RepeatRule) : 'once',
      anchor: Number(rule?.[2] || 0),
      ...rhythm,
    };
    if (stack.length) {
      const parent = stack.at(-1)!.task;
      parent.total++;
      if (column === 'Done') parent.completed++;
    }
    stack.push({ indent, task });
    result.push(task);
  }
  return result;
}
const taskOf = (text: string) => readTasks({ text, title: '', id: '', revision: '' })[0];
/** The line for the next date of a task that repeats. Ticking it anywhere puts this one below it. */
export function nextLine(line: string, task = taskOf(line)): string | null {
  if (!task?.date || task.repeat === 'once') return null;
  const next = following(task);
  if (!next) return null;
  return check.exec(line)![1]! + taskLine({ ...task, ...next, completedOn: undefined, column: 'To do' }).slice(2);
}
/** Record the day on the checked line so reopening tomorrow still identifies the exact successor. */
export function completion(line: string, through?: string) {
  const task = taskOf(line);
  if (!task?.date || task.repeat === 'once') return { line, added: null };
  const done = task.column === 'Done';
  if (done) {
    task.completedOn = task.fromDone ? today() : through && valid(through) && through > task.date ? through : undefined;
  } else if (task.fromDone && !task.completedOn) return { line, added: null };
  if (custom(task) && task.completedOn) {
    const mark = repeatMarker({ ...task, completedOn: done ? task.completedOn : undefined }, task.anchor);
    line = line.replace(marker, (token) => token.replace(/@every:.+/, mark));
  }
  return { line, added: nextLine(line, task) };
}
function changedLine(task: Task, changes: Partial<Entry>) {
  const next = { ...task, ...changes };
  const prefix = check.exec(task.line)![1]!;
  let line = task.line;
  if (Object.keys(changes).some((key) => key !== 'date' && key !== 'column') || changes.date === '') {
    line = prefix + taskLine(next, next.date === task.date ? next.anchor : 0).slice(2);
  } else {
    if (changes.date && next.date !== task.date) {
      if (!valid(changes.date)) throw new Error('Choose a valid date.');
      const nextRule = repeatMarker(next, 0);
      line = task.date ? line.replace(when, (s) => s.replace(task.date, next.date)) : line + ' ' + next.date;
      if (task.anchor) line = line.replace(task.interval ? marker : repeat, ' ' + nextRule);
    }
    if (changes.column && task.column !== next.column) {
      line = line.replace(/\[([ xX])\]/, next.column === 'Done' ? '[x]' : '[ ]').replace(doing, '');
      if (next.column === 'Doing') line += ' @doing';
    }
  }
  return line;
}
export function update(note: NoteFile, task: Task, changes: Partial<Entry>, through?: string) {
  if (task.note !== note.id || task.revision !== note.revision || note.text.slice(task.offset, task.end) !== task.line)
    throw new Error('This note changed. Refresh the board and try again.');
  const next = { ...task, ...changes };
  let line = changedLine(task, changes);
  const before = note.text.slice(0, task.offset),
    end = lineEnd(note.text);
  let after = note.text.slice(task.end);
  if ((task.column === 'Done') !== (next.column === 'Done')) {
    const result = completion(line, through);
    line = result.line;
    const added = result.added;
    if (added && next.column === 'Done') line += end + added;
    // Opened again, a task takes back the next one that its tick made, as long as nobody changed that.
    else if (added && (after + end).startsWith(end + added + end)) after = after.slice(end.length + added.length);
  }
  return { ...note, text: before + line + after };
}
export type LevelMove = 'promote' | 'demote';
/** Use note order, never the order of the visible cards in a lane. */
export function levelTarget(tasks: Task[], task: Task, move: LevelMove) {
  const depth = move === 'promote' ? task.depth - 1 : task.depth;
  const target = tasks.findLast((t) => t.note === task.note && t.offset < task.offset && t.depth <= depth);
  return target?.depth === depth ? target : undefined;
}
/** Change only leading spaces. A promotion must not turn the next sibling into a child. */
export function changeLevel(note: NoteFile, task: Task, move: LevelMove) {
  const rows = readTasks(note);
  const first = rows.findIndex((t) => t.offset === task.offset);
  if (
    note.id !== task.note ||
    note.revision !== task.revision ||
    rows[first]?.line !== task.line ||
    rows[first]?.depth !== task.depth
  )
    throw new Error('This note changed. Refresh the board and try again.');
  const target = levelTarget(rows, task, move);
  const unclear = new Error('The task list is unclear. Open the note to move this task.');
  if (!target) throw unclear;
  const start = rows.indexOf(target);
  let last = first;
  while (rows[last + 1] && rows[last + 1]!.depth > task.depth) last++;
  const next = rows[last + 1];
  if (move === 'promote' && next?.depth === task.depth)
    throw new Error('Another subtask would move too. Promote the last subtask first.');
  const tail = note.text.slice(rows[last]!.end, next?.offset);
  if (/[\r\n][ \t]+\S/.test(tail) || (next && !/^ *\S/.test(next.line))) throw unclear;

  const ids = new Map<string, number>();
  for (const row of rows) {
    // A recurring task can leave its checked dates behind.
    if (row.taskId && (row.column !== 'Done' || row.repeat === 'once')) ids.set(row.taskId, (ids.get(row.taskId) ?? 0) + 1);
  }
  const levels: { indent: number; content: number; child?: number }[] = [];
  const parts = [note.text.slice(0, task.offset)];
  let by = 0;
  for (let i = start; i <= last; i++) {
    const row = rows[i]!;
    const marker = item(row.line);
    if (!marker?.task || /[^ ]/.test(marker.lead + marker.gap) || marker.gap.length > 4) throw unclear;
    if (!row.depth && marker.indent >= 4) throw unclear;
    if (row.taskId ? (ids.get(row.taskId) ?? 0) > 1 : identity.test(row.line))
      throw new Error('A reminder id appears more than once. Review the copies in the note.');
    const gap = i === start ? '' : note.text.slice(rows[i - 1]!.end, row.offset);
    if (i !== start && !/^(?:\r\n?|\n)$/.test(gap)) throw unclear;

    // Each group of siblings must line up under its parent, not in a code block.
    const depth = row.depth - target.depth;
    const parent = levels[depth - 1];
    if (parent) {
      parent.child ??= marker.indent;
      if (marker.indent !== parent.child || marker.indent < parent.content || marker.indent > parent.content + 3) throw unclear;
    }
    if (i === first) {
      const root = levels[0]!;
      if (move === 'demote' && marker.indent !== root.indent) throw unclear;
      by = (move === 'promote' ? root.indent : (root.child ?? root.content)) - marker.indent;
    }
    levels[depth] = { indent: marker.indent, content: marker.indent + marker.sign.length + marker.gap.length };
    if (i < first) continue;
    if (i > first) parts.push(gap);
    parts.push(by < 0 ? row.line.slice(-by) : ' '.repeat(by) + row.line);
  }
  parts.push(note.text.slice(rows[last]!.end));
  return { ...note, text: parts.join('') };
}
export interface TaskEdit {
  task: Task;
  replacement: string;
}
export function previewChange(task: Task, changes: Pick<Partial<Entry>, 'column' | 'date'>): TaskEdit {
  const changed = changedLine(task, changes);
  if (changes.column !== 'Done') return { task, replacement: changed };
  const { line, added } = completion(changed);
  return { task, replacement: added ? line + '\n' + added : line };
}
/** Check every original line before the one save. Offsets always refer to the unmodified note. */
export function applyChanges(note: NoteFile, edits: TaskEdit[]) {
  const parts: string[] = [];
  const end = lineEnd(note.text);
  let cursor = 0;
  for (const { task, replacement } of [...edits].sort((a, b) => a.task.offset - b.task.offset)) {
    if (
      task.column === 'Done' ||
      task.note !== note.id ||
      task.revision !== note.revision ||
      task.offset < cursor ||
      note.text.slice(task.offset, task.end) !== task.line
    )
      throw new Error('This note changed. Review the tasks again.');
    parts.push(note.text.slice(cursor, task.offset), replacement.replace(/\n/g, end));
    cursor = task.end;
  }
  parts.push(note.text.slice(cursor));
  return { ...note, text: parts.join('') };
}
export const lineEnd = (text: string) => text.match(/\r\n|\n|\r/)?.[0] ?? '\n';
export const byDate = (a: Task, b: Task) => a.date.localeCompare(b.date) || a.time.localeCompare(b.time);
export function groups(tasks: Task[], now: string) {
  const tomorrow = shift(now, 1);
  const result = ['Overdue', 'Today', 'Tomorrow', 'Upcoming'].map((name) => ({ name, tasks: [] as Task[] }));
  for (const task of tasks.filter((t) => t.date && t.column !== 'Done').sort(byDate)) {
    result[task.date < now ? 0 : task.date === now ? 1 : task.date === tomorrow ? 2 : 3]!.tasks.push(task);
  }
  return result;
}
