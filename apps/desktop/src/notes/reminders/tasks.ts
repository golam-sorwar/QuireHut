import type { NoteFile } from '@/bindings/NoteFile';
import type { Reminder } from '@/bindings/Reminder';
import { following, readTasks, update, type Task } from '../board/tasks';
import { notebook, saveNote, touched } from '../notebook';
import { alerts, end, finish, reopen, rest, resting, saveReminder } from './schedule';

/** An alert that belongs to a line in a note is known by its id. Its title says which line. */
const sign = 'task-';
export const ofTask = (r: Reminder) => r.id.startsWith(sign) && !!r.note;
/** Something to do in another file, which was put into a note that has a name of its own. */
export const placeSign = 'place-';
export const ofPlace = (r: Reminder) => r.id.startsWith(placeSign);

export function remindTask(task: Task) {
  return saveReminder({
    id: sign + crypto.randomUUID(),
    title: task.title.slice(0, 240),
    date: task.date,
    time: task.time || null,
    repeat: task.repeat,
    zone: Intl.DateTimeFormat().resolvedOptions().timeZone,
    note: task.note,
    state: 'waiting',
    laterUntil: null,
    shown: [],
  });
}
interface Change {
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
/**
 * Which line became which. Those that say the same come first, then those that at least have the same title or time.
 * `longer` is how many letters the note has more than before.
 */
function followed(old: Task[], now: Task[], renamed: Change['renamed'], longer: number) {
  const pairs = new Map<Task, Task>(),
    free = new Set(now);
  const by = (key: (t: Task, was: boolean) => string) => {
    const places = new Map<string, Task[]>();
    for (const t of free) places.set(key(t, false), [...(places.get(key(t, false)) ?? []), t]);
    for (const t of old) {
      const own = pairs.has(t) || !key(t, true) ? undefined : places.get(key(t, true))?.shift();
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
async function match(note: NoteFile, { before, renamed, reversed }: Change) {
  const own = alerts.value.filter((r) => ofTask(r) && r.note === note.id);
  if (!own.length) return;
  const old = before ? readTasks(before) : [],
    now = readTasks(note),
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
  const goOn = (r: Reminder, t: Task) => {
    const title = short(t.title),
      time = t.time || null;
    if (r.state !== 'done' && title === r.title && t.date === r.date && (t.time || null) === r.time && t.repeat === r.repeat)
      return;
    // A task without a time rings at nine, so both are the same moment.
    const same = t.date === r.date && (time ?? '09:00') === (r.time ?? '09:00');
    if (r.state === 'done' && same) steps.push(() => reopen({ ...r, title, time, repeat: t.repeat }));
    else steps.push(() => saveReminder({ ...r, title, date: t.date, time, repeat: t.repeat }));
  };
  const pause = (r: Reminder, t: Task) => {
    const title = short(t.title);
    if (!resting(r) || title !== r.title) steps.push(() => rest({ ...r, title }));
  };
  for (const r of own) {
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
    if (is && isOpen(is) && is.date) {
      taken.add(is);
      goOn(r, is);
    } else if (!active) continue;
    else if (is && isOpen(is)) {
      taken.add(is);
      pause(r, is);
    } else if (rests && is) continue;
    else if (is && (!is.date || r.repeat === 'once')) steps.push(() => finish({ ...r, repeat: 'once' }));
    else loose.push({ r, was, is });
  }
  for (const { r, was, is } of loose) {
    const title = short(renamed && short(renamed.from) === r.title ? renamed.to : r.title);
    // The line of a resting alert went earlier. A new one with a date is another task.
    const other = resting(r) && !was && !!before && !reversed;
    const next = other
        ? undefined
        : first(now, (t) => isOpen(t) && !!t.date && short(t.title) === title && (!before || came.has(t))),
      bare = next || !before ? undefined : first(now, (t) => isOpen(t) && short(t.title) === title && came.has(t));
    if (next) goOn(r, next);
    else if (bare) pause(r, bare);
    else if (resting(r)) continue;
    // The rhythm goes on when only this one was done.
    else if (is) steps.push(() => saveReminder({ ...r, date: following(is).date }));
    else if (was && reversed) steps.push(() => end(r));
    else if (!before && now.some((t) => short(t.title) === title) && !now.some((t) => isOpen(t) && short(t.title) === title))
      steps.push(() => finish(r));
    // Without its line nobody knows what became of the task. An alert too many is better than one too few.
  }
  for (const step of steps) await step();
}
/** Done on an alert ticks its line too, because both are one thing. */
export async function finishBoth(r: Reminder) {
  if (ofTask(r)) {
    const note = await notebook<NoteFile>({ act: 'read', id: r.note! }).catch(() => undefined);
    const same = note ? readTasks(note).filter((t) => isOpen(t) && short(t.title) === r.title) : [];
    // Of several lines with this title only the one with its date and time can be meant.
    const task = same.find((t) => place(t) === place(r)) ?? (same.length === 1 ? same[0] : undefined);
    if (note && task) {
      const saved = await saveNote(update(note, task, { column: 'Done' }));
      touched.value++;
      await matchTasks(saved, { before: note });
      // A line with another date than its alert was ticked all the same.
      const left = alerts.value.find((a) => a.id === r.id);
      if (left?.state !== 'due') return;
      r = left;
    }
  }
  return finish(r);
}
