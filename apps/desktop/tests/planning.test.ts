import { describe, it, expect } from 'vitest';
import { readTasks, update, taskLine, type Entry, groups } from '@/notes/board/tasks';
import { readCalendar, writeCalendar } from '@/notes/calendar/ics';
import { note } from './workspace-examples';

const item: Entry = {
  column: 'To do',
  title: 'Kitchen visit',
  date: '2026-03-30',
  time: '13:10',
  priority: 'high',
  repeat: 'weekly',
};
function tasks(text: string) {
  return readTasks({ ...note, text });
}
describe('planning in Markdown', () => {
  it('reads real tasks, nested items, dates and priorities without treating code samples as tasks', () => {
    const all = tasks(
      '# Trip\n- [ ] Meet the group 2026-03-30 14:30 !high @doing\n  + [x] Lunch\n  + [ ] Walk\n\n```md\n- [ ] Example\n```\n1. [ ] Closing remarks\n',
    );
    expect(all).toHaveLength(4);
    expect(all[0]).toMatchObject({
      title: 'Meet the group',
      date: '2026-03-30',
      time: '14:30',
      priority: 'high',
      column: 'Doing',
      total: 2,
      completed: 1,
    });
    expect(all[1]).toMatchObject({ title: 'Lunch', column: 'Done', depth: 1 });
    expect(all[3]).toMatchObject({ title: 'Closing remarks', date: '', column: 'To do', depth: 0 });
  });
  it('updates only the chosen checkbox, preserving duplicate tasks, line endings and the rest of the note', () => {
    const text = 'Before\r\n* [ ] Review 2026-03-30\r\n* [ ] Review 2026-03-30\r\nAfter';
    const task = tasks(text)[1]!;
    expect(update({ ...note, text }, task, { column: 'Done' }).text).toBe(text.replace('30\r\n* [ ]', '30\r\n* [x]'));
    expect(() => update({ ...note, text, revision: 'changed' }, task, { column: 'Doing' })).toThrow();
    expect(() => update({ ...note, text: 'outside' }, task, { date: '2026-03-31' })).toThrow();
  });
  it('moves a task and changes its date without replacing other words or losing indentation', () => {
    const text = '  - [ ] Review **all** totals 2026-03-30 14:30 !high';
    const moved = update({ ...note, text }, tasks(text)[0]!, { date: '2026-04-04', column: 'Doing' });
    expect(moved.text).toBe('  - [ ] Review **all** totals 2026-04-04 14:30 !high @doing');
    expect(readTasks(moved)[0]).toMatchObject({ date: '2026-04-04', column: 'Doing' });
  });
  it('marks a recurring item done and creates the next open occurrence without losing its monthly anchor', () => {
    const text = '- [ ] Meeting 2024-01-31 @monthly';
    const february = update({ ...note, text }, tasks(text)[0]!, { column: 'Done' });
    expect(february.text).toContain('- [x] Meeting 2024-01-31');
    const next = readTasks(february)[1]!;
    expect(next).toMatchObject({ date: '2024-02-29', column: 'To do', repeat: 'monthly' });
    expect(readTasks(update(february, next, { column: 'Done' }))[2]).toMatchObject({ date: '2024-03-31' });
  });
  it('groups only open dated tasks and excludes completed and undated notes', () => {
    const all = tasks(
      '- [ ] Over 2026-03-28\n- [ ] Now 2026-03-30\n- [ ] Tomorrow 2026-03-31\n- [ ] Later 2026-04-01\n- [x] Old 2026-03-28\n- [ ] No date',
    );
    expect(groups(all, '2026-03-30').map((g) => g.tasks.map((t) => t.title))).toEqual([
      ['Over'],
      ['Now'],
      ['Tomorrow'],
      ['Later'],
    ]);
  });
  it('keeps task titles on one line and rejects a bad date or time', () => {
    expect(() => taskLine({ ...item, title: 'Title\n- [ ] Unwanted' })).toThrow();
    expect(() => taskLine({ ...item, date: '2026-02-29' })).toThrow();
    expect(() => taskLine({ ...item, time: '28:45' })).toThrow();
    expect(tasks(taskLine(item))[0]).toMatchObject(item);
  });
});
describe('calendar files', () => {
  it('exports open dated tasks, folds utf8 lines and round trips punctuation and repeats', () => {
    const escaped = { ...item, title: 'Review; café, room 3 ' + '🏠'.repeat(48) };
    const serialized = writeCalendar(tasks(taskLine(escaped) + '\n- [x] Complete 2026-05-01\n- [ ] Undated'));
    expect(serialized.startsWith('BEGIN:VCALENDAR\r\nVERSION:2.0\r\n')).toBe(true);
    expect(serialized).toContain('DTSTART:20260330T131000');
    expect(serialized).toContain('RRULE:FREQ=WEEKLY');
    expect(serialized).toContain('SUMMARY:Review\\; café\\, room 3');
    expect(serialized).not.toContain('Complete');
    for (const line of serialized.split('\r\n')) expect(new TextEncoder().encode(line).length).toBeLessThanOrEqual(75);
    expect(readCalendar(serialized)).toMatchObject({ items: [escaped], skipped: 0 });
  });
  it('imports all-day events and due tasks while skipping unsupported recurring rules, broken dates and closed tasks', () => {
    const result = readCalendar(
      [
        'BEGIN:VCALENDAR',
        'VERSION:2.0',
        'BEGIN:VEVENT',
        'DTSTART;VALUE=DATE:20260611',
        'SUMMARY:Bring the ',
        ' forms\\, too',
        'END:VEVENT',
        'BEGIN:VTODO',
        'DUE:20260612T150000',
        'SUMMARY:Read plans',
        'END:VTODO',
        'BEGIN:VEVENT',
        'DTSTART:20260231',
        'SUMMARY:Invalid',
        'END:VEVENT',
        'BEGIN:VTODO',
        'DUE:20260612',
        'STATUS:COMPLETED',
        'SUMMARY:Already done',
        'END:VTODO',
        'BEGIN:VEVENT',
        'SUMMARY:No limits',
        'DTSTART:20260613',
        'RRULE:FREQ=DAILY;COUNT=4',
        'END:VEVENT',
        'END:VCALENDAR',
      ].join('\n'),
    );
    expect(result.items).toMatchObject([
      { title: 'Bring the forms, too', date: '2026-06-11', time: '' },
      { title: 'Read plans', date: '2026-06-12', time: '15:00' },
    ]);
    expect(result.skipped).toBe(3);
    expect(() => readCalendar('anything')).toThrow();
  });
});
