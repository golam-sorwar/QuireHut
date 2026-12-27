import { beforeEach, expect, it, vi } from 'vitest';
import type { Reminder } from '@/bindings/Reminder';
import { check, alerts, finish, later, due } from '@/notes/reminders/schedule';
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
