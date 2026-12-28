import { it, expect } from 'vitest';
import { scheduled, nextDates, dueDate } from '@/notes/dates';
import type { Reminder } from '@/bindings/Reminder';
function rule(values: Partial<Reminder>): Reminder {
  return {
    id: 'n',
    title: 'Review',
    date: '2024-01-31',
    time: null,
    zone: 'Europe/Dublin',
    repeat: 'monthly',
    note: null,
    state: 'waiting',
    laterUntil: null,
    shown: [],
    ...values,
  };
}
it('uses the last day in short months and remembers the original day', () => {
  expect(nextDates(rule({}), '2024-01-31')).toEqual(['2024-02-29', '2024-03-31', '2024-04-30']);
  expect(nextDates(rule({ date: '2023-01-31' }), '2023-01-31')[0]).toBe('2023-02-28');
});
it('skips weekends and advances weekly from the saved day', () => {
  expect(nextDates(rule({ repeat: 'weekdays' }), '2024-02-01')).toEqual(['2024-02-02', '2024-02-05', '2024-02-06']);
  expect(nextDates(rule({ repeat: 'weekly' }), '2024-02-01')).toEqual(['2024-02-07', '2024-02-14', '2024-02-21']);
  expect(nextDates(rule({ repeat: 'once' }), '2024-01-31')).toEqual([]);
});
it('moves a missing Dublin time forward and chooses the first occurrence of a repeated hour', () => {
  const r = rule({ time: '01:30', repeat: 'daily' });
  expect(scheduled(r, '2024-03-31')).toBe(Date.parse('2024-03-31T01:30:00Z'));
  expect(scheduled(r, '2024-10-27')).toBe(Date.parse('2024-10-27T00:30:00Z'));
  const now = Date.parse('2024-10-27T01:40:00Z');
  expect(dueDate(r, now)).toBe('2024-10-27');
  expect(dueDate({ ...r, shown: ['2024-10-27'] }, now)).toBeNull();
});
it('keeps nine in the saved zone during a trip, including non-hour offsets', () => {
  expect(scheduled(rule({}), '2024-06-30')).toBe(Date.parse('2024-06-30T08:00:00Z'));
  expect(scheduled(rule({ zone: 'Asia/Kathmandu' }), '2024-06-30')).toBe(Date.parse('2024-06-30T03:15:00Z'));
});
it('shows a missed occurrence only once after sleep, even across a weekend', () => {
  const r = rule({ repeat: 'weekdays' });
  const now = Date.parse('2024-02-05T08:59:00Z');
  expect(dueDate(r, now)).toBe('2024-02-02');
  expect(dueDate({ ...r, shown: ['2024-02-02'] }, now)).toBeNull();
  expect(dueDate({ ...r, shown: ['2024-02-02'] }, now + 60000)).toBe('2024-02-05');
  expect(dueDate({ ...r, state: 'done' }, now)).toBeNull();
  expect(dueDate({ ...r, laterUntil: now + 60000 }, now)).toBeNull();
  expect(dueDate({ ...r, repeat: 'once' }, now)).toBe('2024-01-31');
  expect(dueDate({ ...r, repeat: 'once', date: '2024-02-05' }, now)).toBeNull();
});
it('rejects invalid calendar days, times and zones', () => {
  expect(() => scheduled(rule({}), '2023-02-29')).toThrow();
  expect(() => scheduled(rule({ time: '25:01' }))).toThrow();
  expect(() => scheduled(rule({ zone: 'Dublin/Unknown' }))).toThrow();
});
