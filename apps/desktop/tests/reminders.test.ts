import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Reminder } from '@/bindings/Reminder';
import { check, alerts, finish, later, due, saveReminder, upcomingDates } from '@/notes/reminders/schedule';
const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const now = Date.parse('2026-03-30T10:00:00Z');
let stored: Reminder[], notifications: number;
beforeEach(() => {
  notifications = 0;
  alerts.value = [];
  stored = [
    {
      id: 'one',
      title: 'Private note',
      date: '2026-03-29',
      time: null,
      zone: 'Europe/Dublin',
      repeat: 'once',
      note: 'note',
      state: 'waiting',
      shown: [],
      laterUntil: null,
    },
  ];
  call.mockImplementation(async (_, { ask }) => {
    if (ask.act === 'list') return structuredClone(stored);
    stored[0] = JSON.parse(JSON.stringify(ask.reminder));
    if (ask.act === 'show') notifications++;
    return stored[0];
  });
});
it('lists a missed reminder once through sleeping, restarting and denied notifications', async () => {
  await Promise.all([check(now), check(now)]);
  expect(notifications).toBe(1);
  expect(due.value).toHaveLength(1);
  expect(stored[0]!.shown).toEqual(['2026-03-29']);
  alerts.value = [];
  await check(now);
  expect(due.value).toHaveLength(1);
  expect(notifications).toBe(1);
  await finish(due.value[0]!);
  expect(due.value).toHaveLength(0);
  await check(now + 86400000);
  expect(due.value).toHaveLength(0);
});
it('returns a snoozed item once, and advances a repeating item from its original date', async () => {
  stored[0]!.repeat = 'daily';
  await check(now);
  await later(due.value[0]!, now);
  await check(now + 500000);
  expect(due.value).toHaveLength(0);
  await check(now + 3600000);
  expect(due.value).toHaveLength(1);
  expect(notifications).toBe(2);
  await finish(due.value[0]!);
  await check(now + 4000000);
  expect(due.value).toHaveLength(0);
  await check(now + 86400000);
  expect(due.value).toHaveLength(1);
  expect(notifications).toBe(3);
});

afterEach(() => {
  vi.restoreAllMocks();
});
it('keeps the occurrence that fell due while the reminder was being edited', async () => {
  vi.spyOn(Date, 'now').mockReturnValue(now);
  stored[0]!.repeat = 'daily';
  const draft = { ...stored[0]! };
  await Promise.all([check(now), saveReminder(draft)]);
  await saveReminder({ ...draft, title: 'Revised title', time: '09:00' });
  await check(now);
  expect(notifications).toBe(1);
  expect(stored[0]).toMatchObject({ title: 'Revised title', state: 'due', shown: ['2026-03-30'] });
});
it('keeps Later and Done through edits that do not reschedule the reminder', async () => {
  vi.spyOn(Date, 'now').mockReturnValue(now);
  const draft = { ...stored[0]! };
  await check(now);
  await later(due.value[0]!, now);
  await saveReminder({ ...draft, title: 'Edited while waiting' });
  expect(stored[0]).toMatchObject({ state: 'waiting', laterUntil: now + 3600000, shown: [draft.date] });
  expect(notifications).toBe(1);
  await check(now + 3600000);
  expect(notifications).toBe(2);
  await finish(due.value[0]!);
  await saveReminder(draft);
  expect(stored[0]!.state).toBe('done');
  expect(notifications).toBe(2);
});
it('starts a new schedule when the time changes, even for an already shown date', async () => {
  vi.spyOn(Date, 'now').mockReturnValue(now);
  stored[0]!.repeat = 'daily';
  stored[0]!.date = '2026-03-30';
  await check(now);
  await saveReminder({ ...stored[0]!, time: '13:00' });
  expect(stored[0]).toMatchObject({ state: 'waiting', laterUntil: null, shown: [] });
  await check(Date.parse('2026-03-30T12:00:00Z'));
  expect(notifications).toBe(2);
  expect(stored[0]!.shown).toEqual(['2026-03-30']);
});
it('shows only the next three future occurrences of an existing repeat, in its saved zone', () => {
  const monthly: Reminder = { ...stored[0]!, repeat: 'monthly', date: '2025-01-31' };
  const morning = Date.parse('2026-03-31T07:59:00Z');
  expect(upcomingDates(monthly, morning)).toEqual(['2026-03-31', '2026-04-30', '2026-05-31']);
  expect(upcomingDates(monthly, morning + 60000)).toEqual(['2026-04-30', '2026-05-31', '2026-06-30']);
  expect(upcomingDates({ ...monthly, date: '2026-06-30' }, morning)).toEqual(['2026-06-30', '2026-07-30', '2026-08-30']);
});

it('changes the linked place without repeating the due notification', async () => {
  await check(now);
  const place = 'd3c49502-5537-40ba-9fc9-1a9dd69e1538';
  await saveReminder({ ...stored[0]!, place });
  expect(stored[0]!.place).toBe(place);
  expect(notifications).toBe(1);
  await saveReminder({ ...stored[0]!, place: undefined });
  expect(stored[0]!.place).toBeUndefined();
  expect(notifications).toBe(1);
});
