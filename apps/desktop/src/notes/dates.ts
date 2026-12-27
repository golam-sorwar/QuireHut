import type { Reminder } from '@/bindings/Reminder';

type Rule = Pick<Reminder, 'date' | 'time' | 'repeat' | 'zone'>;
const day = 86400000;
const calendar = (ms: number) => new Date(ms).toISOString().slice(0, 10);
function midnight(date: string) {
  const ms = Date.parse(date + 'T00:00:00Z');
  if (!Number.isFinite(ms) || calendar(ms) !== date) throw new RangeError('Choose a calendar date.');
  return ms;
}
const zones = new Map<string, Intl.DateTimeFormat>();
function localClock(ms: number, zone: string) {
  let fmt = zones.get(zone);
  if (!fmt) {
    fmt = new Intl.DateTimeFormat('en-GB', {
      timeZone: zone,
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
      hourCycle: 'h23',
    });
    if (zones.size >= 32) zones.clear();
    zones.set(zone, fmt);
  }
  const parts = Object.fromEntries(fmt.formatToParts(ms).map((p) => [p.type, p.value]));
  return Date.UTC(+parts.year!, +parts.month! - 1, +parts.day!, +parts.hour!, +parts.minute!);
}
export function localDate(ms: number, zone: string) {
  return calendar(localClock(ms, zone));
}

/** Return milliseconds on the real clock. Look on both sides of a clock
 * change. In a fold take the first reading, in a gap advance by its width. */
export function scheduled(r: Rule, date = r.date) {
  const time = r.time ?? '09:00';
  if (!/^([01]\d|2[0-3]):[0-5]\d$/.test(time)) throw new RangeError('Choose a time.');
  const wall = midnight(date) + (+time.slice(0, 2) * 60 + +time.slice(3)) * 60000;
  const before = wall - day,
    after = wall + day;
  const first = wall + before - localClock(before, r.zone);
  const second = wall + after - localClock(after, r.zone);
  if (first === second) return first;
  const earlier = Math.min(first, second);
  return localClock(earlier, r.zone) === wall ? earlier : Math.max(first, second);
}
function monthly(current: number, offset: number, anchor: number) {
  const d = new Date(current);
  const month = d.getUTCMonth() + offset;
  const end = new Date(Date.UTC(d.getUTCFullYear(), month + 1, 0)).getUTCDate();
  return Date.UTC(d.getUTCFullYear(), month, Math.min(end, new Date(anchor).getUTCDate()));
}
/** Latest occurrence on or before a calendar day. Skip straight to it even after a long sleep. */
function latest(r: Rule, limit: number): number | null {
  const anchor = midnight(r.date);
  if (limit < anchor) return null;
  let candidate = limit;
  switch (r.repeat) {
    case 'once':
      return anchor;
    case 'monthly':
      candidate = monthly(limit, 0, anchor);
      if (candidate > limit) candidate = monthly(limit, -1, anchor);
      break;
    case 'weekly':
      candidate = limit - ((limit - anchor) % (7 * day));
      break;
    case 'weekdays':
      while ([0, 6].includes(new Date(candidate).getUTCDay())) candidate -= day;
  }
  return candidate < anchor ? null : candidate;
}
export function nextDates(r: Rule, after = r.date, count = 3): string[] {
  const anchor = midnight(r.date);
  let cursor = midnight(after);
  const result: string[] = [];
  while (result.length < count) {
    if (cursor < anchor) cursor = anchor;
    else if (r.repeat === 'once') break;
    else if (r.repeat === 'monthly') {
      const current = monthly(cursor, 0, anchor);
      cursor = current > cursor ? current : monthly(cursor, 1, anchor);
    } else if (r.repeat === 'weekly') cursor = cursor + 7 * day - ((cursor - anchor) % (7 * day));
    else cursor += day;
    if (r.repeat === 'weekdays') while ([0, 6].includes(new Date(cursor).getUTCDay())) cursor += day;
    result.push(calendar(cursor));
  }
  return result;
}
/** A shown reminder can remain in the due list. Only an unseen occurrence triggers a new notification. */
export function dueDate(r: Reminder, now: number): string | null {
  if (r.state === 'done' || (r.laterUntil !== null && r.laterUntil > now)) return null;
  const today = localDate(now, r.zone);
  const last = latest(r, midnight(today) - (scheduled(r, today) > now ? day : 0));
  if (last === null) return null;
  const date = calendar(last);
  return r.shown.includes(date) ? null : date;
}
