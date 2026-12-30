import type { RepeatRule } from '@/bindings/RepeatRule';
import { nextDates } from '../dates';

export interface Rhythm {
  date: string;
  repeat: RepeatRule;
  interval?: number;
  yearly?: boolean;
  on?: string;
  until?: string;
  fromDone?: boolean;
  completedOn?: string;
  anchor?: number;
}
export const today = (now = new Date()) =>
  [now.getFullYear(), String(now.getMonth() + 1).padStart(2, '0'), String(now.getDate()).padStart(2, '0')].join('-');
export const shift = (date: string, days: number) => new Date(Date.parse(date) + days * 86400000).toISOString().slice(0, 10);
export function valid(date: string) {
  return /^\d{4}-\d{2}-\d{2}$/.test(date) && Number.isFinite(Date.parse(date)) && shift(date, 0) === date;
}

export const week = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday'];
export const codes = week.map((day) => day.slice(0, 2).toUpperCase());
const units = { once: '', daily: 'day', weekdays: 'weekday', weekly: 'week', monthly: 'month' };
const unit = (r: Rhythm) => (r.yearly ? 'year' : units[r.repeat]);
export function repeatName(r: Rhythm) {
  if (r.repeat === 'once') return '';
  const count = r.interval ?? 1;
  if (r.repeat === 'monthly' && !r.yearly && r.anchor === 31)
    return count === 1 ? 'Every month-end' : `Every ${count} months at month-end`;
  const name = count === 1 ? `Every ${unit(r)}` : `Every ${count} ${unit(r)}s`;
  return name;
}
export const custom = (r: Rhythm) => !!(r.yearly || (r.interval ?? 1) !== 1 || r.on || r.until || r.fromDone);

// One token keeps an older reader from mistaking a limited rule for an unlimited one.
export const marker =
  /(?:^|\s)@every:([1-9]\d{0,2})(day|weekday|week|month|year)s?(?::on=([A-Z]{2}(?:,[A-Z]{2}){0,6}))?(?::day=([1-9]|[12]\d|3[01]))?(?::until=(\d{4}-\d{2}-\d{2}))?(?::(done|through)(?:=(\d{4}-\d{2}-\d{2}))?)?(?=\s|$)/;
export function readRhythm(text: string, date: string) {
  const parts = marker.exec(text);
  if (!parts || !date) return;
  const [, n, word, on, day, until, done, completedOn] = parts;
  if (done === 'through' && !completedOn) return;
  const repeat = word === 'year' ? 'monthly' : (Object.keys(units) as RepeatRule[]).find((key) => units[key] === word);
  if (!repeat || (on && repeat !== 'weekly') || (day && repeat !== 'monthly')) return;
  if (on && codes.filter((code) => on.split(',').includes(code)).join(',') !== on) return;
  if ((until && (!valid(until) || until < date)) || (completedOn && !valid(completedOn))) return;
  return {
    repeat,
    interval: Number(n),
    yearly: word === 'year',
    on,
    anchor: Number(day ?? 0),
    until,
    fromDone: done === 'done',
    completedOn,
  };
}
export function repeatMarker(r: Rhythm, anchor: number) {
  if (r.repeat === 'once') return '';
  const day = r.repeat === 'monthly' && anchor;
  if (!custom(r)) return '@' + r.repeat + (day ? ':' + day : '');
  const n = r.interval ?? 1;
  if (!Number.isInteger(n) || n < 1 || n > 999) throw new Error('Choose a repeat interval from 1 to 999.');
  if (r.until && (!valid(r.until) || r.until < r.date)) throw new Error('Choose an end date on or after the task date.');
  return [
    `@every:${n}${unit(r)}${n === 1 ? '' : 's'}`,
    r.on && 'on=' + r.on,
    day && 'day=' + day,
    r.until && 'until=' + r.until,
    r.completedOn ? (r.fromDone ? 'done=' : 'through=') + r.completedOn : r.fromDone && 'done',
  ]
    .filter(Boolean)
    .join(':');
}

/** Weeks start on Monday. Stay in this week while it still has selected days. */
function weekOffset(date: string, interval: number, on: string) {
  const here = (new Date(date).getUTCDay() + 6) % 7;
  const days = on.split(',').map((code) => codes.indexOf(code));
  return (days.find((d) => d > here) ?? days[0]! + interval * 7) - here;
}
/** Move the anchor close to the last missed date without iterating over years of tasks. */
function resume(r: Rhythm, through: string) {
  const start = new Date(r.date),
    end = new Date(through);
  const n = r.interval ?? 1;
  if (r.repeat === 'monthly') {
    const period = n * (r.yearly ? 12 : 1);
    const months = (end.getUTCFullYear() - start.getUTCFullYear()) * 12 + end.getUTCMonth() - start.getUTCMonth();
    // This month's occurrence could still be ahead, so include it in the final check.
    start.setUTCMonth(start.getUTCMonth() + Math.max(0, Math.floor(months / period) - 1) * period, 1);
    return start.toISOString().slice(0, 10);
  }
  // Whole weeks preserve both the weekday selection and the count of working days.
  const period = n * (r.repeat === 'daily' ? 1 : 7);
  return shift(r.date, Math.floor((end.getTime() - start.getTime()) / 86400000 / period) * period);
}
export function following(r: Rhythm) {
  if (!r.date || r.repeat === 'once') return null;
  const completed = r.completedOn ?? today();
  // Keep dates distinct even when an upcoming task was ticked early.
  const late = r.fromDone && completed > r.date;
  const through = !r.fromDone && r.completedOn && r.completedOn > r.date ? r.completedOn : '';
  let base = through ? resume(r, through) : late ? completed : r.date;
  const n = r.interval ?? 1;
  const anchor = r.repeat === 'monthly' ? (!late && r.anchor) || new Date(late ? completed : r.date).getUTCDate() : 0;
  // At most seven selected weekdays, five working-day intervals or two monthly steps remain.
  do {
    const date = advance(r, base, n, anchor);
    if (!valid(date) || (r.until && date > r.until)) return null;
    base = date;
  } while (base <= through);
  return { date: base, anchor };
}
function advance(r: Rhythm, base: string, n: number, anchor: number) {
  if (r.repeat === 'monthly') {
    const d = new Date(base);
    d.setUTCMonth(d.getUTCMonth() + n * (r.yearly ? 12 : 1) + 1, 0);
    d.setUTCDate(Math.min(anchor, d.getUTCDate()));
    return d.toISOString().slice(0, 10);
  }
  if (r.on) return shift(base, weekOffset(base, n, r.on));
  if (n === 1) return nextDates({ date: base, repeat: r.repeat, time: null, zone: 'UTC' }, base, 1)[0]!;
  if (r.repeat === 'weekdays') {
    const day = (new Date(base).getUTCDay() + 6) % 7;
    return shift(base, n + 2 * Math.floor((Math.min(day, 4) + n) / 5) - Math.max(0, day - 4));
  }
  return shift(base, n * (r.repeat === 'weekly' ? 7 : 1));
}

/** A completion-based preview assumes each future task is done on its due date. */
export function taskDates(r: Rhythm) {
  if (
    !valid(r.date) ||
    r.repeat === 'once' ||
    (r.until && r.until < r.date) ||
    !Number.isInteger(r.interval ?? 1) ||
    (r.interval ?? 1) < 1 ||
    (r.interval ?? 1) > 999
  )
    return [];
  const dates = [r.date];
  while (dates.length < 3) {
    const next = following(r);
    if (!next) break;
    dates.push(next.date);
    r = { ...r, ...next };
  }
  return dates;
}
