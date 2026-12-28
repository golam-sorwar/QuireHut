/** Finds a day, a time and a repetition in words such as "Call Aoife tomorrow at 3, every week". Works on this computer
 * alone, knows English words and leaves everything it is not sure about in the text. */
import type { RepeatRule } from '@/bindings/RepeatRule';
import { shift, today, valid } from './board/tasks';

export interface PlainDate {
  /** The words without the ones that were understood. */
  title: string;
  date: string;
  time: string;
  repeat: RepeatRule;
}
const days = ['sunday', 'monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday'];
const months = ['jan', 'feb', 'mar', 'apr', 'may', 'jun', 'jul', 'aug', 'sep', 'oct', 'nov', 'dec'];
const month =
  '(jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|june?|july?|aug(?:ust)?|sep(?:t(?:ember)?)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)';
const dayName = '(' + days.join('|') + ')';
const shortDay = '(sun|mon|tue|tues|wed|thu|thur|thurs|fri|sat)';
const parts: Record<string, string> = { morning: '09:00', noon: '12:00', afternoon: '15:00', evening: '19:00', night: '20:00' };
const two = (n: number) => String(n).padStart(2, '0');
const written = (y: number, m: number, d: number) => `${y}-${two(m)}-${two(d)}`;
/** The same day some months later, or the last one of a shorter month. */
function monthsLater(date: string, count: number) {
  const d = new Date(date),
    last = new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth() + count + 1, 0));
  last.setUTCDate(Math.min(d.getUTCDate(), last.getUTCDate()));
  return last.toISOString().slice(0, 10);
}

export function plainDate(text: string, now = new Date()): PlainDate {
  const day = today(now);
  let rest = text,
    date = '',
    time = '',
    /** The part of the day that was named, which says what "at 8" means. */
    part = '',
    repeat: RepeatRule = 'once';
  /** Takes the first place that fits out of the words, when it makes sense. */
  function take(pattern: string, use: (m: RegExpExecArray) => boolean | void): boolean {
    const m = new RegExp('(?<![\\p{L}\\p{N}/.:-])(?:' + pattern + ")(?![\\p{L}\\p{N}/:-]|['’]\\p{L}|\\.\\d)", 'iu').exec(rest);
    if (!m || use(m) === false) return false;
    // A mark stands for what was taken, so that words around it never grow together into something else.
    rest = rest.slice(0, m.index) + '\u0001' + rest.slice(m.index + m[0].length);
    return true;
  }
  // A rhythm that a task cannot have is left to the person, with everything that belongs to it.
  if (/\bevery\s+(?:other|second|third|two|three|\d)/i.test(text)) return { title: text.trim(), date, time, repeat };
  const weekday = (name: string) => {
    const want = days.findIndex((d) => d.startsWith(name.toLowerCase().slice(0, 3)));
    return shift(day, ((want - new Date(day).getUTCDay() + 6) % 7) + 1);
  };
  const clock = (hour: number, minute: number, half?: string, exact = false) => {
    if (minute > 59 || hour > 23 || (half && (hour < 1 || hour > 12))) return false;
    if (half) hour = (hour % 12) + (/^p/i.test(half) ? 12 : 0);
    else if (part && part !== 'morning') {
      // Twelve and the first hours of a night come after midnight.
      const late = part === 'night' || part === 'evening';
      if (hour === 12) hour = late ? 0 : 12;
      else if (hour > (late ? 4 : 0) && hour < 12) hour += 12;
    }
    // Without more words, an hour from one to seven means the afternoon.
    else if (!part && !exact && hour >= 1 && hour <= 7) hour += 12;
    time = two(hour) + ':' + two(minute);
    if (date && hour < 5 && (part === 'night' || part === 'evening')) date = shift(date, 1);
  };
  const ofDay = (name: string | undefined) => {
    if (name) time = parts[(part = name.toLowerCase())]!;
  };
  const spell = '(?:\\s+(morning|afternoon|evening|night))?';

  // ---- how often ----
  if (
    !take(`every\\s+${dayName}${spell}`, (m) => {
      repeat = 'weekly';
      date = weekday(m[1]!);
      ofDay(m[2]);
    }) &&
    !take('every\\s+(morning|afternoon|evening|night)', (m) => {
      repeat = 'daily';
      ofDay(m[1]);
    })
  )
    take('(?:every\\s+(day|weekday|week|month)|(daily|weekly|monthly))', (m) => {
      const word = (m[1] ?? m[2])!.toLowerCase();
      repeat = word === 'weekday' ? 'weekdays' : /^da/.test(word) ? 'daily' : /^w/.test(word) ? 'weekly' : 'monthly';
    });

  // ---- which day ----
  const named = (d: number, name: string, year?: string) => {
    const m = months.indexOf(name.toLowerCase().slice(0, 3)) + 1;
    let y = Number(year ?? day.slice(0, 4));
    if (!year && written(y, m, d) < day) y++;
    if (!valid(written(y, m, d))) return false;
    date = written(y, m, d);
  };
  const count = '(\\d{1,3}|an?|one|two|three)';
  const number = (s: string) => ({ a: 1, an: 1, one: 1, two: 2, three: 3 })[s.toLowerCase()] ?? Number(s);
  if (!date)
    void (
      take('(?:on\\s+)?(\\d{4}-\\d{2}-\\d{2})', (m) => {
        if (!valid(m[1]!)) return false;
        date = m[1]!;
      }) ||
      take(`tomorrow${spell}`, (m) => {
        date = shift(day, 1);
        ofDay(m[1]);
      }) ||
      take('tonight', () => {
        date = day;
        ofDay('night');
      }) ||
      take('today|this\\s+(morning|afternoon|evening)', (m) => {
        date = day;
        ofDay(m[1]);
      }) ||
      take(`(?:on\\s+)?(\\d{1,2})(?:st|nd|rd|th)?\\s+(?:of\\s+)?${month}\\.?(?:\\s+(\\d{4}))?`, (m) =>
        named(Number(m[1]), m[2]!, m[3]),
      ) ||
      take(`(?:on\\s+)?${month}\\.?\\s+(\\d{1,2})(?:st|nd|rd|th)?(?:,?\\s+(\\d{4}))?`, (m) => named(Number(m[2]), m[1]!, m[3])) ||
      take(`(?:(?:on|next|this)\\s+)?${dayName}${spell}`, (m) => {
        date = weekday(m[1]!);
        ofDay(m[2]);
      }) ||
      take(`(?:on|next)\\s+${shortDay}`, (m) => {
        date = weekday(m[1]!);
      }) ||
      take(`in\\s+${count}\\s+(day|week|month|hour|minute|min)s?`, (m) => {
        const n = number(m[1]!),
          unit = m[2]!.toLowerCase();
        if (unit === 'day' || unit === 'week') date = shift(day, n * (unit === 'week' ? 7 : 1));
        else if (unit === 'month') date = monthsLater(day, n);
        else {
          const then = new Date(now.getTime() + n * (unit === 'hour' ? 3600000 : 60000));
          date = today(then);
          time = two(then.getHours()) + ':' + two(then.getMinutes());
        }
      }) ||
      take('next\\s+(week|month)', (m) => {
        date = /week/i.test(m[1]!) ? shift(day, 7) : monthsLater(day, 1);
      })
    );

  // ---- at what time ----
  take('(?<=at\\s+\\d{1,2}(?::\\d{2})?\\s+)(?:in\\s+the\\s+(morning|afternoon|evening)|at\\s+(night))', (m) =>
    ofDay(m[1] ?? m[2]),
  );
  const half = '\\s?([ap])\\.?m\\.?';
  const timed =
    take(`(?:at\\s+)?(\\d{1,2})(?::(\\d{2}))?${half}`, (m) => clock(Number(m[1]), Number(m[2] ?? 0), m[3])) ||
    take('(at\\s+)?(\\d{1,2}):(\\d{2})', (m) => clock(Number(m[2]), Number(m[3]), undefined, m[2]!.length > 1)) ||
    take('at\\s+(noon|midnight)', (m) => {
      time = /noon/i.test(m[1]!) ? '12:00' : '00:00';
      // The midnight of today is the one that still comes.
      if (/midnight/i.test(m[1]!) && date && (date === day || part)) date = shift(date, 1);
    });
  // "at 3" can also begin "at 3 schools", so only an end or another day beside it makes it a time.
  if (!timed)
    void (
      take("at\\s+(\\d{1,2})(?:\\s+o['’]clock)?(?=\\s*(?:$|[,;.!?\\u0001]))", (m) => clock(Number(m[1]), 0)) ||
      take('(?<=\\u0001\\s*)at\\s+(\\d{1,2})', (m) => clock(Number(m[1]), 0))
    );

  if (!date && (time || repeat !== 'once')) {
    const clockNow = two(now.getHours()) + ':' + two(now.getMinutes());
    date = time && time <= clockNow ? shift(day, 1) : day;
    if ((repeat as RepeatRule) === 'weekdays') while ([0, 6].includes(new Date(date).getUTCDay())) date = shift(date, 1);
  }
  const title = rest
    .replace(/\s*[,;]?\s*\u0001(?=\s*(?:[,;]?\s*\u0001)*\s*[,;.]?\s*$)/g, '')
    .replace(/^(?:\s*\u0001\s*[,;:]?)+/, '')
    .replace(/\s*\u0001\s*/g, ' ')
    .replace(/([,;])(?:\s*[,;])+/g, '$1')
    .replace(/\s+/g, ' ')
    .replace(/[\s,;]+$/, '')
    .trim();
  return { title: title || text.trim(), date, time, repeat };
}
