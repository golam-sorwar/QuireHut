import { scheduled } from '../dates';
import { blank, valid, today, type Task, type Entry } from '../board/tasks';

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
export function writeCalendar(tasks: Task[]) {
  const lines = ['BEGIN:VCALENDAR', 'VERSION:2.0', 'PRODID:-//QuireHut//Tasks//EN', 'CALSCALE:GREGORIAN'];
  const stamp = compress(new Date().toISOString().slice(0, 19)) + 'Z';
  for (const task of tasks) {
    if (!task.date || task.column === 'Done') continue;
    const start = task.time
      ? 'DTSTART:' + compress(task.date + 'T' + task.time) + '00'
      : 'DTSTART;VALUE=DATE:' + compress(task.date);
    const name = task.title.replace(/[\p{Cc}]/gu, ' ').replace(/([\\;,])/g, '\\$1');
    lines.push(
      'BEGIN:VEVENT',
      'UID:' + task.note + '-' + task.offset + '@quirehut.local',
      'DTSTAMP:' + stamp,
      start,
      'SUMMARY:' + name,
    );
    if (task.priority !== 'normal') lines.push('PRIORITY:' + (task.priority === 'high' ? 1 : 9));
    if (task.repeat !== 'once') lines.push('RRULE:' + repeat[task.repeat]);
    lines.push('END:VEVENT');
  }
  lines.push('END:VCALENDAR', '');
  return lines.map(fold).join('\r\n');
}

function event(lines: string[]) {
  const item = blank();
  let at = '',
    zone = '';
  for (const line of lines) {
    const sep = line.indexOf(':');
    if (sep < 0) continue;
    const [field, ...options] = line.slice(0, sep).split(';');
    const value = line.slice(sep + 1);
    switch (field?.toUpperCase()) {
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
          zone = options.find((s) => s.startsWith('TZID='))?.slice(5) ?? '';
        }
        break;
      case 'PRIORITY':
        item.priority = Number(value) > 5 ? 'low' : Number(value) > 0 && Number(value) < 5 ? 'high' : 'normal';
        break;
      case 'STATUS':
        if (['CANCELLED', 'COMPLETED'].includes(value)) return;
        break;
      case 'RRULE': {
        const rule = Object.entries(repeat).find(([, v]) => v === value);
        if (!rule) return;
        item.repeat = rule[0] as Entry['repeat'];
        break;
      }
      case 'EXDATE':
      case 'RDATE':
      case 'RECURRENCE-ID':
        return;
    }
  }
  const date = /^(\d{4})(\d\d)(\d\d)(?:T(\d\d)(\d\d)(?:[0-5]\d)?(Z)?)?$/.exec(at);
  if (!item.title || !date || /(?:^|\s)(?:!(?:high|low)|@(?:doing|daily|weekly|weekdays|monthly))(?=\s|$)/.test(item.title))
    return;
  item.date = [date[1], date[2], date[3]].join('-');
  if (!valid(item.date)) return;
  if (date[4]) {
    item.time = date[4] + ':' + date[5];
    if (!/^(?:[01]\d|2[0-3]):[0-5]\d$/.test(item.time)) return;
    if (zone || date[6]) {
      const instant = new Date(scheduled({ ...item, zone: date[6] ? 'UTC' : zone }));
      item.date = today(instant);
      item.time = String(instant.getHours()).padStart(2, '0') + ':' + String(instant.getMinutes()).padStart(2, '0');
    }
  }
  return item;
}

// Only plain task details are imported. Never visit a URL or copy alarms, executable actions or attachments.
export function readCalendar(text: string) {
  if (utf8.encode(text).length > 2 * 1024 * 1024) throw new Error('Choose a calendar under 2 MiB.');
  const lines = text
    .replace(/^\uFEFF/, '')
    .replace(/\r\n?/g, '\n')
    .replace(/\n[ \t]/g, '')
    .trim()
    .split('\n');
  if (lines.shift() !== 'BEGIN:VCALENDAR' || lines.pop() !== 'END:VCALENDAR') throw new Error('Choose an iCalendar file (.ics).');
  const items: Entry[] = [];
  let fields: string[] = [],
    part = '',
    nested = 0,
    skipped = 0;
  for (const line of lines) {
    if (!part) {
      if (/^BEGIN:(VEVENT|VTODO)$/.test(line)) {
        part = line.slice(6);
        fields = [];
        nested = 0;
      }
      continue;
    }
    if (line.startsWith('BEGIN:')) nested++;
    if (nested) {
      if (line.startsWith('END:')) nested--;
      continue;
    }
    if (line === 'END:' + part) {
      try {
        const task = event(fields);
        if (task) items.push(task);
        else skipped++;
      } catch {
        skipped++;
      }
      part = '';
    } else fields.push(line);
  }
  return { items, skipped: skipped + Number(!!part) };
}
