import { scheduled } from '../dates';
import { blank, extraCalendarIds, readTasks, taskLine, today, type Task, type Entry, type TaskEdit } from '../board/tasks';
import { calendarTime, series } from './series';

const compress = (s: string) => s.replace(/[-:]/g, '');
const repeat = {
  once: '',
  daily: 'FREQ=DAILY',
  weekdays: 'FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR',
  weekly: 'FREQ=WEEKLY',
  monthly: 'FREQ=MONTHLY',
};
const utf8 = new TextEncoder();
function fold(line: string) {
  let count = 0,
    text = '';
  for (const point of line) {
    const n = utf8.encode(point).length;
    if (count + n > 75) {
      text += '\r\n ';
      count = 1;
    }
    text += point;
    count += n;
  }
  return text;
}
const localZone = () => Intl.DateTimeFormat().resolvedOptions().timeZone;
const monthDay = (task: Entry) => task.anchor || Number(task.date.slice(-2));
function matchesMonth(task: Entry) {
  const date = new Date(task.date);
  const last = new Date(Date.UTC(date.getUTCFullYear(), date.getUTCMonth() + 1, 0)).getUTCDate();
  return date.getUTCDate() === Math.min(last, monthDay(task));
}
/** Older lines have no marker. Moving the line or adding text above it must not change its UID. */
function uid(task: Pick<Task, 'calendarUid' | 'taskId' | 'note' | 'title' | 'date' | 'time'>) {
  if (task.calendarUid) return task.calendarUid;
  if (task.taskId) return task.taskId;
  let hash = 0xcbf29ce484222325n;
  for (const byte of utf8.encode([task.note, task.title, task.date, task.time].join('\n')))
    hash = BigInt.asUintN(64, (hash ^ BigInt(byte)) * 0x100000001b3n);
  return 'task-' + hash.toString(16);
}
/** A series and its expanded dates cannot coexist. Check both sides before accepting either, regardless of file order. */
function overlappingSeries(ids: Set<string>) {
  const conflicts = new Set<string>();
  for (const id of ids) {
    const parent = /^\d{8}\.(.+)$/.exec(id)?.[1];
    if (parent && ids.has(parent)) {
      conflicts.add(parent);
      conflicts.add(id);
    }
  }
  return conflicts;
}
export function writeCalendar(tasks: Task[], zoneOf: (task: Task) => string = localZone) {
  const lines = ['BEGIN:VCALENDAR', 'VERSION:2.0', 'PRODID:-//Tasks//EN', 'CALSCALE:GREGORIAN'];
  const stamp = compress(new Date().toISOString().slice(0, 19)) + 'Z';
  const seen = new Set<string>();
  const written = new Map<string, { what: string; notes: Set<string> }>();
  for (const task of tasks) {
    if (!task.date || task.column === 'Done') continue;
    if (extraCalendarIds(task).length) throw new Error('A task has more than one calendar id. Review it before exporting.');
    const id = uid(task);
    // An action that was carried into another note is the same event, as long as both lines say the same. Two copies in
    // one note are a mistake that a person has to look at.
    const when = [task.date, task.time, task.time && zoneOf(task), task.repeat, task.anchor];
    const what = JSON.stringify([task.title, task.priority, ...when]);
    const twin = written.get(id);
    if (twin?.what === what && !twin.notes.has(task.note)) {
      twin.notes.add(task.note);
      continue;
    }
    written.set(id, { what, notes: new Set([task.note]) });
    if (seen.has(id)) throw new Error('Two tasks have the same calendar id. Review the copies before exporting.');
    seen.add(id);
    const zone = task.time ? new Intl.DateTimeFormat('en', { timeZone: zoneOf(task) }).resolvedOptions().timeZone : '';
    const start = task.time
      ? (zone === 'UTC' ? 'DTSTART:' : `DTSTART;TZID=${zone}:`) +
        compress(task.date + 'T' + task.time) +
        (zone === 'UTC' ? '00Z' : '00')
      : 'DTSTART;VALUE=DATE:' + compress(task.date);
    const name = task.title.replace(/[\p{Cc}]/gu, ' ').replace(/([\\;,])/g, '\\$1');
    lines.push('BEGIN:VEVENT', 'UID:' + id, 'DTSTAMP:' + stamp, start, 'SUMMARY:' + name);
    if (task.priority !== 'normal') lines.push('PRIORITY:' + (task.priority === 'high' ? 1 : 9));
    if (task.repeat === 'monthly' && !matchesMonth(task)) throw new Error('Check the monthly task date before exporting.');
    // A plain monthly rule skips short months. The earlier of the two dates keeps our last-day fallback.
    if (task.repeat === 'monthly' && monthDay(task) > 28)
      lines.push(`RRULE:FREQ=MONTHLY;BYMONTHDAY=${monthDay(task)},-1;BYSETPOS=1`);
    else if (task.repeat !== 'once') lines.push('RRULE:' + repeat[task.repeat]);
    lines.push('END:VEVENT');
  }
  if (overlappingSeries(seen).size) throw new Error('Choose either the series or its separate dates before exporting.');
  lines.push('END:VCALENDAR', '');
  return lines.map(fold).join('\r\n');
}

function event(lines: string[], budget: { left: number }) {
  const item = blank();
  let at = '',
    zone = '',
    rule = '';
  const dates: { value: string; zone: string }[] = [];
  const seen = new Set<string>();
  for (const line of lines) {
    const sep = line.indexOf(':');
    if (sep < 0) {
      if (line.trim()) return;
      else continue;
    }
    const [name, ...options] = line.slice(0, sep).split(';');
    const field = name!.toUpperCase();
    if (['UID', 'DTSTART', 'DUE', 'SUMMARY', 'RRULE', 'STATUS'].includes(field) && seen.has(field)) return;
    seen.add(field);
    const value = line.slice(sep + 1);
    const tz = options.find((s) => /^TZID=/i.test(s))?.slice(5) ?? '';
    if (
      ['DTSTART', 'DUE', 'EXDATE'].includes(field) &&
      (options.some((o) => !/^(?:TZID=[\w+/-]{1,128}|VALUE=DATE(?:-TIME)?)$/i.test(o)) ||
        options.filter((s) => /^TZID=/i.test(s)).length > 1)
    )
      return;
    switch (field) {
      case 'UID':
        if (!/^[a-zA-Z0-9._@+-]{1,255}$/.test(value)) return;
        item.calendarUid = value;
        break;
      case 'SUMMARY':
        item.title = value
          .replace(/\\([\\,;nN])/g, (_s, c: string) => (c.toLowerCase() === 'n' ? ' ' : c))
          .replace(/[\p{Cc}]/gu, ' ')
          .trim();
        break;
      case 'DUE':
      case 'DTSTART':
        if (!at || field === 'DUE') {
          at = value;
          zone = tz;
        }
        break;
      case 'PRIORITY':
        item.priority = Number(value) > 5 ? 'low' : Number(value) > 0 && Number(value) < 5 ? 'high' : 'normal';
        break;
      case 'STATUS':
        if (['CANCELLED', 'COMPLETED'].includes(value.toUpperCase())) return;
        break;
      case 'RRULE':
        if (!value || options.length || value.length > 256) return;
        rule = value.toUpperCase();
        break;
      case 'EXDATE':
        for (const date of value.split(',')) dates.push({ value: date, zone: tz });
        break;
      case 'EXRULE':
      case 'RDATE':
      case 'RECURRENCE-ID':
        return;
    }
  }
  const start = calendarTime(at);
  if (!item.title || item.title.length > 600 || !start || (zone && (!start.time || start.utc))) return;
  item.date = start.date;
  item.time = start.time;
  if (start.utc) zone = 'UTC';
  // A summary is data, never a second date, a task marker or a repeat command.
  const parsed = readTasks({ id: '', title: '', revision: '', text: taskLine(item) })[0];
  if (!parsed || parsed.title !== item.title || parsed.date !== item.date || parsed.repeat !== 'once') return;
  const excluded = new Set<string>();
  for (const d of dates) {
    const exception = calendarTime(d.value);
    if (!rule || !exception || exception.time !== item.time || (exception.utc ? 'UTC' : d.zone) !== zone) return;
    excluded.add(exception.date);
  }
  if (rule && seen.has('DUE') && seen.has('DTSTART')) return;
  const monthly = /^FREQ=MONTHLY;BYMONTHDAY=(29|30|31),-1;BYSETPOS=1$/.exec(rule);
  if (monthly) {
    item.anchor = Number(monthly[1]);
    if (!matchesMonth(item)) return;
    rule = repeat.monthly;
  }
  const simple = Object.entries(repeat).find(([, v]) => v === rule);
  let occurrences = [item.date];
  if (simple && !excluded.size) {
    item.repeat = simple[0] as Entry['repeat'];
    // A wall clock in another zone cannot be turned into one fixed local repeat across clock changes.
    if (item.repeat !== 'once' && zone && zone !== localZone()) return;
    if (item.repeat === 'monthly' && !monthly && monthDay(item) > 28) return;
  } else {
    // Each expanded date needs a stable key for reimport. A floating list of identical names cannot supply one.
    if (!item.calendarUid || item.calendarUid.length > 246) return;
    const expanded = series(item, zone, rule, excluded, budget);
    if (!expanded?.length) return;
    occurrences = expanded;
  }
  return occurrences.map((date) => {
    const entry = { ...item, date };
    if (!simple) entry.calendarUid = compress(date) + '.' + item.calendarUid;
    if (zone) {
      const instant = new Date(scheduled({ ...entry, zone }));
      entry.date = today(instant);
      entry.time = String(instant.getHours()).padStart(2, '0') + ':' + String(instant.getMinutes()).padStart(2, '0');
    }
    return entry;
  });
}

// Only plain task details are imported. Never visit a URL or copy alarms, executable actions or attachments.
export function readCalendar(text: string, known: Task[] = []) {
  if (utf8.encode(text).length > 2 * 1024 * 1024) throw new Error('Choose a calendar under 2 MiB.');
  const lines = text
    .replace(/^\uFEFF/, '')
    .replace(/\r\n?/g, '\n')
    .replace(/\n[ \t]/g, '')
    .trim()
    .split('\n');
  if (lines.shift() !== 'BEGIN:VCALENDAR' || lines.pop() !== 'END:VCALENDAR') throw new Error('Choose an iCalendar file (.ics).');
  const events: string[][] = [];
  const counts = new Map<string, number>();
  let fields: string[] = [],
    part = '',
    nested = 0,
    skipped = 0;
  for (const line of lines) {
    if (!part) {
      if (/^BEGIN:(VEVENT|VTODO)$/i.test(line)) {
        part = line.slice(6).toUpperCase();
        fields = [];
        nested = 0;
      }
      continue;
    }
    if (/^BEGIN:/i.test(line)) nested++;
    if (nested) {
      if (/^END:/i.test(line)) nested--;
      continue;
    }
    if (line.toUpperCase() === 'END:' + part) {
      events.push(fields);
      part = '';
    } else {
      fields.push(line);
      const id = /^UID(?:;[^:]*)?:(.+)$/i.exec(line)?.[1];
      if (id) counts.set(id, (counts.get(id) ?? 0) + 1);
    }
  }
  const candidates: Entry[] = [];
  const explicit = new Set<string>();
  const budget = { left: 20000 };
  let bytes = 0;
  for (const fields of events) {
    let batch;
    try {
      // A second event may be a cancelled or modified instance. Do not import the master alone.
      const id = fields.find((s) => /^UID[:;]/i.test(s));
      if (!id || counts.get(id.slice(id.indexOf(':') + 1)) === 1) batch = event(fields, budget);
    } catch {
      // Invalid time zone or task syntax.
    }
    if (!batch) {
      skipped++;
      continue;
    }
    for (const item of batch) {
      if (item.calendarUid) explicit.add(item.calendarUid);
      item.calendarUid ??= uid({ ...item, note: '' });
      bytes += utf8.encode(taskLine(item)).length + 1;
      if (candidates.length >= 10000 || bytes > 2 * 1024 * 1024)
        throw new Error('Too many dates for one note. Choose a smaller calendar.');
      candidates.push(item);
    }
  }
  const saved = new Map<string, Task | null>();
  for (const task of known) {
    const id = uid(task);
    const others = extraCalendarIds(task);
    saved.set(id, others.length || saved.has(id) ? null : task);
    for (const other of others) saved.set(other, null);
  }
  const ids = new Set(saved.keys());
  for (const item of candidates) ids.add(item.calendarUid!);
  const overlaps = overlappingSeries(ids);
  const items: Entry[] = [],
    updates: TaskEdit[] = [],
    conflicts: string[] = [];
  let existing = 0;
  const seen = new Set<string>();
  for (const item of candidates) {
    const id = item.calendarUid!;
    if (seen.has(id)) throw new Error('Two calendar entries have the same id. Review the file before importing.');
    seen.add(id);
    if (overlaps.has(id)) {
      conflicts.push(item.title);
      continue;
    }
    const old = saved.get(id);
    if (old === undefined) items.push(item);
    else if (
      old &&
      old.title === item.title &&
      old.date === item.date &&
      old.time === item.time &&
      old.repeat === item.repeat &&
      (old.repeat !== 'monthly' || monthDay(old) === monthDay(item)) &&
      old.priority === item.priority
    )
      existing++;
    else {
      conflicts.push(item.title);
      // Only replace plain lines from an earlier import. Never strip extra local markup or reopen a finished task.
      if (!old || old.column === 'Done' || old.taskId || old.calendarUid !== id || !explicit.has(id)) continue;
      try {
        if (taskLine(old) === old.line) updates.push({ task: old, replacement: taskLine({ ...item, column: old.column }) });
      } catch {
        // A hand-edited line with conflicting markers needs manual review.
      }
    }
  }
  return { items, existing, updates, conflicts, skipped: skipped + Number(!!part) };
}
