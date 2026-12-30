import { shift, valid, type Entry } from '../board/tasks';
import { scheduled } from '../dates';

export function calendarTime(value: string) {
  const parts = /^(\d{4})(\d\d)(\d\d)(?:T([01]\d|2[0-3])([0-5]\d)(?:00)?(Z)?)?$/.exec(value);
  if (!parts) return;
  const date = [parts[1], parts[2], parts[3]].join('-');
  if (date < '0100-01-01' || !valid(date)) return;
  return { date, time: parts[4] ? `${parts[4]}:${parts[5]}` : '', utc: !!parts[6] };
}

const days = ['MO', 'TU', 'WE', 'TH', 'FR', 'SA', 'SU'];
const weekday = (date: string) => (new Date(date).getUTCDay() + 6) % 7;

/** Expand only bounded rules. COUNT includes excluded occurrences, and UNTIL includes its last instant. */
export function series(item: Entry, zone: string, rule: string, excluded: Set<string>, budget: { left: number }) {
  const fields = new Map<string, string>();
  for (const part of rule.split(';')) {
    const match = /^(FREQ|INTERVAL|COUNT|UNTIL|BYDAY)=([^=]+)$/.exec(part);
    if (!match || fields.has(match[1]!)) return;
    fields.set(match[1]!, match[2]!);
  }
  const freq = fields.get('FREQ') ?? '';
  if (!['DAILY', 'WEEKLY', 'MONTHLY', 'YEARLY'].includes(freq)) return;
  const interval = fields.get('INTERVAL') ?? '1',
    count = fields.get('COUNT'),
    until = fields.get('UNTIL');
  if (!/^[1-9]\d{0,3}$/.test(interval) || !!count === !!until) return;
  if (count && (!/^[1-9]\d{0,4}$/.test(count) || Number(count) > 10000)) return;
  const stop = until ? calendarTime(until) : undefined;
  if (until && (!stop || !!stop.time !== !!item.time || stop.utc !== !!zone)) return;
  const limit = stop && zone ? scheduled({ ...item, date: stop.date, time: stop.time, zone: 'UTC' }) : undefined;
  const first = weekday(item.date);
  const chosen = fields
    .get('BYDAY')
    ?.split(',')
    .map((day) => days.indexOf(day))
    .sort((a, b) => a - b) ?? [first];
  if (
    fields.has('BYDAY') &&
    (freq !== 'WEEKLY' ||
      chosen.length > 7 ||
      chosen.includes(-1) ||
      !chosen.includes(first) ||
      new Set(chosen).size !== chosen.length)
  )
    return;
  const dates: string[] = [];
  const start = new Date(item.date);
  let seen = 0;
  for (let step = 0; budget.left-- > 0; step += Number(interval)) {
    let batch: string[];
    if (freq === 'WEEKLY') batch = chosen.map((day) => shift(item.date, 7 * step + day - first));
    else if (freq === 'DAILY') batch = [shift(item.date, step)];
    else {
      const next = new Date(
        Date.UTC(start.getUTCFullYear(), start.getUTCMonth() + step * (freq === 'YEARLY' ? 12 : 1), start.getUTCDate()),
      );
      if (next.getUTCFullYear() > 9999) return;
      // iCalendar skips 31 April rather than moving it to 30 April or 1 May.
      if (next.getUTCDate() !== start.getUTCDate()) continue;
      batch = [next.toISOString().slice(0, 10)];
    }
    for (const date of batch) {
      if (!valid(date)) return;
      if (date < item.date) continue;
      if (stop && (limit !== undefined ? scheduled({ ...item, zone }, date) > limit : date + item.time > stop.date + stop.time))
        return dates;
      if (++seen > 10000) return;
      if (!excluded.has(date)) dates.push(date);
      if (seen === Number(count)) return dates;
    }
  }
}
