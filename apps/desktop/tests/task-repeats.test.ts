import { afterEach, expect, it, vi } from 'vitest';
import { Lines } from '@/lib/markdown/text';
import { blank, nextLine, readTasks, taskLine, update } from '@/notes/board/tasks';
import { tickTasks } from '@/notes/write/ticks';

const note = (text: string) => ({
  id: 'n',
  text,
  revision: '1',
  title: 'Tasks',
  modified: 1,
  tags: [],
  links: [],
  pinned: false,
});
const first = (line: string) => readTasks(note(line))[0]!;
afterEach(() => {
  vi.useRealTimers();
});

it.each([
  ['2024-01-31', '@every:2months', ['2024-03-31', '2024-05-31', '2024-07-31']],
  ['2024-02-29', '@every:1year', ['2025-02-28', '2026-02-28', '2027-02-28', '2028-02-29']],
  ['2026-12-25', '@every:2weekdays', ['2026-12-29', '2026-12-31', '2027-01-04']],
  ['2026-12-28', '@every:2weeks:on=MO,WE', ['2026-12-30', '2027-01-11', '2027-01-13']],
  ['2026-12-27', '@every:2weeks:on=MO,SU', ['2027-01-04', '2027-01-10', '2027-01-18']],
  ['2024-02-29', '@monthly:31', ['2024-03-31', '2024-04-30', '2024-05-31']],
] as const)('keeps the calendar rhythm from %s with %s after each save', (start, marker, dates) => {
  let line = `1. [ ] Water #plants ${start} 09:30 !high ${marker}`;
  for (const date of dates) {
    line = nextLine(line)!;
    expect(line).toContain(`1. [ ] Water #plants ${date} 09:30 !high `);
    expect(taskLine(first(line))).toBe(line.replace('1.', '-'));
  }
});

it('stops on an inclusive end date and at the last representable day without appending a malformed line', () => {
  const line = '- [ ] Water 2028-02-27 @every:2days:until=2028-02-29';
  const next = nextLine(line)!;
  expect(next).toBe(line.replace('02-27', '02-29'));
  expect(nextLine(next)).toBeNull();
  for (const marker of ['@daily', '@monthly', '@every:999years']) expect(nextLine('- [ ] Water 9999-12-31 ' + marker)).toBeNull();
  expect(() => update(note(line), first(line), { date: '2028-03-01' })).toThrow(/end/i);
});

it('uses the completion date on the board and in the editor and can reopen a day later', () => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date(2028, 1, 28, 17));
  const line = '- [ ] Water 2028-02-20 @every:2days:done';
  const done = update(note(line), first(line), { column: 'Done' });
  expect(done.text).toContain('\n- [ ] Water 2028-03-01 @every:2days:done');
  const lines = new Lines(line);
  lines.apply(tickTasks(lines, 5)!.edits);
  expect(lines.all()).toEqual(done.text);
  vi.setSystemTime(new Date(2028, 1, 29, 17));
  expect(update(done, first(done.text), { column: 'To do' }).text).toBe(line);
  lines.apply(tickTasks(lines, 5)!.edits);
  expect(lines.all()).toBe(line);
  const edited = note(done.text.replace('03-01', '03-02'));
  expect(update(edited, first(edited.text), { column: 'To do' }).text).toContain('2028-03-02');
});

it('leaves malformed rules in the text instead of interpreting part as a broader schedule', () => {
  for (const rule of [
    '0days',
    '1000weeks',
    '1week:on=MO,MO',
    '2days:on=MO',
    '1year:until=2027-02-29',
    '2days @daily',
    '2days @every:1year',
  ]) {
    const line = `- [ ] Water 2027-01-01 @every:${rule}`;
    expect(first(line).title).toContain('@every:' + rule);
    expect(nextLine(line)).toBeNull();
  }
  const task = { ...blank('2027-01-01'), title: 'Water', repeat: 'weekly' as const };
  for (const interval of [0, -1, 1.5, 1000]) expect(() => taskLine({ ...task, interval })).toThrow();
  expect(() => taskLine({ ...task, title: 'Water @daily', interval: 2 })).toThrow(/repeat/);
});
