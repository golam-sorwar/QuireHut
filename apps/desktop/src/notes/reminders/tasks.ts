import type { NoteFile } from '@/bindings/NoteFile';
import type { Reminder } from '@/bindings/Reminder';
import { following, readTasks, update, type Task } from '../board/tasks';
import { custom, shift } from '../board/repeats';
import { localDate, scheduled } from '../dates';
import { notebook, saveNote, touched } from '../notebook';
import { alerts, due, end, finish, later, reopen, rest, resting, saveReminder } from './schedule';

const sign = 'task-';
// A missing marker must never fall back to the matching rules for older notes.
const linked = 'task-line-';
const byId = (r: Reminder) => r.id.startsWith(linked);
// A custom series lives in the note. Schedule only the open occurrence, never a broader native repeat.
const alarmRule = (task: Task) =>
  custom(task) || (task.repeat === 'monthly' && task.anchor && task.anchor !== Number(task.date.slice(-2)))
    ? 'once'
    : task.repeat;
export const ofTask = (r: Reminder) => r.id.startsWith(sign) && !!r.note;
/** Something to do in another file, which was put into a note that has a name of its own. */
export const placeSign = 'place-';
export const ofPlace = (r: Reminder) => r.id.startsWith(placeSign);

export function taskZones() {
  const local = Intl.DateTimeFormat().resolvedOptions().timeZone;
  const zones = new Map(alerts.value.filter(byId).map((r) => [r.note + r.id, r.zone]));
  return (task: Task) => zones.get(task.note + linked + task.taskId) ?? local;
}

export const rings = (taskId: string) => alerts.value.some((r) => r.id === linked + taskId && r.state !== 'done');

export function remindTask(task: Task) {
  if (!task.taskId) throw new Error('Give this task an id before setting a reminder.');
  return saveReminder({
    id: linked + task.taskId,
    title: task.title.slice(0, 240),
    date: task.date,
    time: task.time || null,
    repeat: alarmRule(task),
    zone: Intl.DateTimeFormat().resolvedOptions().timeZone,
    note: task.note,
    place: task.place,
    state: 'waiting',
    laterUntil: null,
    shown: [],
  });
}
interface Change {
  /** An external refresh may already be out of date when its turn comes. */
  external?: boolean;
  /** The note as it was, which tells what became of each line. */
  before?: NoteFile;
  /** A title that was changed on the board. */
  renamed?: { from: string; to: string };
  /** A change was taken back or done again, so lines that are gone or back were meant to be. */
  reversed?: boolean;
}
const short = (title: string) => title.trim().slice(0, 240);
const place = (t: { title: string; date: string; time?: string | null }) => [short(t.title), t.date, t.time ?? ''].join('\n');
const isOpen = (t: Task) => t.column !== 'Done';
/** Never let the order of lines or alerts break a tie. */
function unique<T>(items: Iterable<T>, key: (item: T) => string) {
  const map = new Map<string, T | null>();
  for (const item of items) {
    const k = key(item);
    if (k) map.set(k, map.has(k) ? null : item);
  }
  return map;
}
/** A series leaves its checked dates behind. Two open lines, duplicate dates or a checked copy are ambiguous. */
function identified(tasks: Task[]) {
  const lines = new Map<string, Task | null>();
  const dates = new Set<string>();
  for (const t of tasks) {
    if (!t.taskId) continue;
    const key = linked + t.taskId;
    const previous = lines.get(key);
    if (previous === null) continue;
    if (
      previous &&
      (dates.has(key + t.date) ||
        (isOpen(previous) && isOpen(t)) ||
        (!isOpen(previous) && previous.repeat === 'once') ||
        (!isOpen(t) && t.repeat === 'once'))
    ) {
      lines.set(key, null);
      continue;
    }
    dates.add(key + t.date);
    if (!previous || isOpen(t) || (!isOpen(previous) && previous.date < t.date)) lines.set(key, t);
  }
  return lines;
}
/**
 * Which line became which. Those that say the same come first, then those that at least have the same title or time.
 * `longer` is how many letters the note has more than before.
 */
function followed(old: Task[], now: Task[], renamed: Change['renamed'], longer: number) {
  const pairs = new Map<Task, Task>(),
    free = new Set(now);
  const by = (key: (t: Task, was: boolean) => string) => {
    const places = unique(free, (t) => key(t, false));
    for (const [k, t] of unique(old, (t) => (pairs.has(t) ? '' : key(t, true)))) {
      if (!t) continue;
      const own = places.get(k);
      if (own) pairs.set(t, own);
      if (own) free.delete(own);
    }
  };
  by((t) => place(t) + isOpen(t));
  by(place);
  by((t, was) => short(was && renamed && short(renamed.from) === short(t.title) ? renamed.to : t.title));
  by((t) => (t.date && t.time ? t.date + t.time : ''));
  // When one line went and one came in its place, it was written anew. A date or a time that is missing now is only half
  // written, so the alert stays as it is until the line is whole.
  const gone = old.filter((t) => isOpen(t) && !pairs.has(t)),
    came = [...free].filter(isOpen),
    [was, is] = [gone[0], came[0]];
  const here = was && is && (was.offset === is.offset || was.end + longer === is.end);
  if (gone.length === 1 && came.length === 1 && here && (is.date || !was.date) && (is.time || !was.time)) pairs.set(was, is);
  return pairs;
}
let queue: Promise<unknown> = Promise.resolve();
/** After a note was saved its alerts follow the lines they belong to, wherever those were ticked, moved or opened again. */
export function matchTasks(note: NoteFile, change: Change = {}): Promise<void> {
  const result = queue.then(() => match(note, change));
  queue = result.catch(() => {});
  return result;
}
async function match(note: NoteFile, { before, renamed, reversed, external }: Change) {
  const own = alerts.value.filter((r) => ofTask(r) && r.note === note.id);
  if (!own.length) return;
  const past = before ? readTasks(before) : [],
    present = readTasks(note),
    ids = identified(present),
    former = identified(past),
    old = past.filter((t) => !t.taskId),
    now = present.filter((t) => !t.taskId),
    previously = unique(old, place),
    current = unique(now, place),
    activeAlerts = unique(
      own.filter((r) => !byId(r) && r.state !== 'done'),
      place,
    ),
    pairs = followed(old, now, renamed, note.text.length - (before?.text.length ?? 0)),
    /** Lines that did not already stand open in the note before. */
    fresh = new Set(now);
  /** Lines that were not open before, or had another title. */
  const came = new Set(now);
  for (const [was, is] of pairs) {
    if (!isOpen(was)) continue;
    fresh.delete(is);
    if (short(was.title) === short(is.title) || (renamed && short(renamed.from) === short(was.title))) came.delete(is);
  }
  // A line belongs to one alert, and an alert to one line.
  const taken = new Set<Task>();
  const first = (list: Iterable<Task>, fits: (t: Task) => boolean) => {
    for (const t of list)
      if (!taken.has(t) && fits(t)) {
        taken.add(t);
        return t;
      }
  };
  const loose: { r: Reminder; was?: Task; is?: Task }[] = [],
    steps: (() => Promise<unknown>)[] = [];
  /** The place a task line carries, which the alert opens. It follows the line while the alert's own place came from
   * this line; a place chosen for the alert itself is never replaced. */
  const placeOf = (t: Task, r: Reminder) => {
    if (t.place === r.place) return r.place;
    const was = former.get(r.id)?.place;
    return r.place === undefined || r.place === was ? t.place : r.place;
  };
  const goOn = (r: Reminder, t: Task) => {
    const title = short(t.title),
      repeat = alarmRule(t),
      time = t.time || null,
      linePlace = byId(r) ? placeOf(t, r) : r.place;
    if (
      r.state !== 'done' &&
      title === r.title &&
      t.date === r.date &&
      time === r.time &&
      repeat === r.repeat &&
      linePlace === r.place
    )
      return;
    // A task without a time rings at nine, so both are the same moment.
    const same = t.date === r.date && (time ?? '09:00') === (r.time ?? '09:00');
    if (r.state === 'done' && same) steps.push(() => reopen({ ...r, title, time, repeat, place: linePlace }));
    else steps.push(() => saveReminder({ ...r, title, date: t.date, time, repeat, place: linePlace }));
  };
  const checked = (r: Reminder, task: Task) => {
    // Without an open successor a one-off alarm has nothing more to follow.
    const next = alarmRule(task) === 'once' ? null : following(task);
    steps.push(() => (next ? saveReminder({ ...r, date: next.date }) : end(r)));
  };
  const pause = (r: Reminder, t: Task) => {
    const title = short(t.title);
    if (!resting(r) || title !== r.title) steps.push(() => rest({ ...r, title }));
  };
  for (const r of own) {
    if (byId(r)) {
      const line = ids.get(r.id);
      if (line === null) continue;
      if (!line) {
        if (reversed && former.get(r.id)) steps.push(() => end(r));
      } else if (isOpen(line)) {
        if (r.state === 'done' && !resting(r) && !reversed && former.get(r.id)?.column !== 'Done') continue;
        if (line.date) goOn(r, line);
        else pause(r, line);
      } else if (r.state !== 'done' && (line.repeat === 'once' || line.date === r.date)) checked(r, line);
      continue;
    }
    if (previously.get(place(r)) === null || current.get(place(r)) === null || activeAlerts.get(place(r)) === null) continue;
    const rests = resting(r),
      active = rests || r.state !== 'done';
    const undated = (t: Task) => isOpen(t) && !t.date && short(t.title) === r.title;
    // A line that was ticked without its date keeps the alert to itself, so another task of this name cannot wake it.
    const was = rests
      ? (first(old, (t) => undated(t) && !!pairs.get(t)?.date) ??
        first(old, undated) ??
        first(old, (t) => !isOpen(t) && !t.date && short(t.title) === r.title))
      : first(old, (t) => isOpen(t) === active && place(t) === place(r));
    const is = was
      ? pairs.get(was)
      : active || reversed
        ? (first(now, (t) => isOpen(t) && place(t) === place(r) && (active || fresh.has(t))) ??
          (active ? now.find((t) => !isOpen(t) && place(t) === place(r)) : undefined))
        : undefined;
    if (is && (current.get(place(is)) === null || (!before && alarmRule(is) !== r.repeat))) continue;
    if (is && !isOpen(is) && place(is) !== place(r) && !rests) continue;
    if (is && isOpen(is) && is.date) {
      taken.add(is);
      goOn(r, is);
    } else if (!active) continue;
    else if (is && isOpen(is)) {
      taken.add(is);
      pause(r, is);
    } else if (rests && is) continue;
    else if (is && (!is.date || is.repeat === 'once')) steps.push(() => finish({ ...r, repeat: 'once' }));
    else loose.push({ r, was, is });
  }
  for (const { r, was, is } of loose) {
    const title = short(renamed && short(renamed.from) === r.title ? renamed.to : r.title);
    if (!before) {
      // A deleted line and a new one can have the same title and time. Only an exact occurrence is safe.
      if (is) checked(r, is);
      continue;
    }
    // The line of a resting alert went earlier. A new one with a date is another task.
    if (resting(r) && !was && !reversed) continue;
    const candidates = now.filter((t) => !taken.has(t) && isOpen(t) && short(t.title) === title && came.has(t));
    if (candidates.length > 1) continue;
    const next = candidates[0];
    if (next) {
      taken.add(next);
      if (next.date) goOn(r, next);
      else pause(r, next);
    } else if (resting(r)) continue;
    // The rhythm goes on when only this one was done.
    else if (is) checked(r, is);
    else if (was && reversed) steps.push(() => end(r));
    // Without its line nobody knows what became of the task. An alert too many is better than one too few.
  }
  if (external && steps.length) {
    const latest = await notebook<NoteFile>({ act: 'read', id: note.id });
    if (latest?.revision !== note.revision || latest.id !== note.id) return;
  }
  for (const step of steps) await step();
}
export class TaskChanged extends Error {
  constructor() {
    super('The task changed or has a copy. Open the note to review it.');
  }
}
function taskFor(note: NoteFile, r: Reminder) {
  const tasks = note ? readTasks(note) : [];
  const task = byId(r)
    ? identified(tasks).get(r.id)
    : unique(
        tasks.filter((t) => !t.taskId),
        place,
      ).get(place(r));
  const matches = alerts.value.filter(
    (a) => ofTask(a) && a.note === r.note && a.state !== 'done' && place(a) === place(r) && (byId(r) ? a.id === r.id : !byId(a)),
  );
  if (
    !task ||
    !isOpen(task) ||
    place(task) !== place(r) ||
    note.id !== r.note ||
    alarmRule(task) !== r.repeat ||
    matches.length !== 1 ||
    matches[0]!.id !== r.id ||
    matches[0]!.state !== r.state ||
    matches[0]!.repeat !== r.repeat ||
    matches[0]!.zone !== r.zone ||
    matches[0]!.shown.at(-1) !== r.shown.at(-1)
  )
    throw new TaskChanged();
  return task;
}
export function snoozeFor(task: Task) {
  const reminder = due.value.find(
    (r) =>
      ofTask(r) &&
      r.note === task.note &&
      place(r) === place(task) &&
      r.repeat === alarmRule(task) &&
      (task.taskId ? r.id === linked + task.taskId : !byId(r)),
  );
  if (!reminder) return;
  return async () => {
    const note = await notebook<NoteFile>({ act: 'read', id: task.note });
    if (note?.revision !== task.revision || taskFor(note, reminder).offset !== task.offset) throw new TaskChanged();
    await later(reminder);
  };
}
export function taskControlsRepeat(note: NoteFile, r: Reminder) {
  return (
    ofTask(r) &&
    readTasks(note).some(
      (t) => (byId(r) ? linked + t.taskId === r.id : place(t) === place(r)) && isOpen(t) && alarmRule(t) !== t.repeat,
    )
  );
}
/** Editing a reminder cannot leave its checklist behind or overwrite an external edit. */
export async function editTaskReminder(r: Reminder, revision: string) {
  const note = await notebook<NoteFile>({ act: 'read', id: r.note! });
  const current = alerts.value.find((a) => a.id === r.id);
  if (!current || note?.revision !== revision || current.note !== r.note) throw new TaskChanged();
  const task = taskFor(note, current);
  if (place(current) !== place(r) || current.repeat !== r.repeat) {
    const title = current.title === r.title ? task.title : r.title;
    const linkedRule = alarmRule(task) !== task.repeat;
    if (linkedRule && r.repeat !== current.repeat) throw new TaskChanged();
    const next = update(note, task, { title, time: r.time ?? '', date: r.date, repeat: linkedRule ? task.repeat : r.repeat });
    const lines = readTasks(next);
    const written = byId(r)
      ? identified(lines).get(r.id)
      : unique(
          lines.filter((t) => !t.taskId),
          place,
        ).get(place(r));
    if (
      !written ||
      written.offset !== task.offset ||
      written.title !== title ||
      place(written) !== place(r) ||
      alarmRule(written) !== r.repeat
    )
      throw new TaskChanged();
    if (
      !byId(r) &&
      alerts.value.some(
        (a) => ofTask(a) && !byId(a) && a.note === r.note && a.id !== r.id && a.state !== 'done' && place(a) === place(r),
      )
    )
      throw new TaskChanged();
    const saved = await saveNote(next);
    touched.value++;
    if (saved.id !== note.id && !note.revision.startsWith('import-')) throw new TaskChanged();
  }
  await saveReminder(r);
}
/** Done on an alert ticks its line too, because both are one thing. */
export async function finishBoth(r: Reminder) {
  if (!ofTask(r)) return finish(r);
  const note = await notebook<NoteFile>({ act: 'read', id: r.note! });
  const task = taskFor(note, r);
  let through = r.shown.at(-1);
  if (through && custom(task) && !task.fromDone) {
    const now = Date.now(),
      day = localDate(now, r.zone);
    through = scheduled(r, day) > now ? shift(day, -1) : day;
  }
  const saved = await saveNote(update(note, task, { column: 'Done' }, through));
  touched.value++;
  if (saved.id !== note.id && !note.revision.startsWith('import-')) throw new TaskChanged();
  await matchTasks(saved, { before: note });
}
