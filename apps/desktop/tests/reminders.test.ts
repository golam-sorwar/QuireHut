import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Reminder } from '@/bindings/Reminder';
import * as bridge from '@/lib/bridge';
import { notices } from '@/lib/store';
import DueList from '@/notes/reminders/DueList.vue';
import ReminderClock from '@/notes/reminders/ReminderClock.vue';
import {
  check,
  alerts,
  finish,
  later,
  due,
  saveReminder,
  upcomingDates,
  missedRepeats,
  openAlert,
} from '@/notes/reminders/schedule';
const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const now = Date.parse('2026-03-30T10:00:00Z');
let stored: Reminder[], notifications: number;
let desktopAlert: string;
beforeEach(() => {
  notifications = 0;
  desktopAlert = 'unknown';
  notices.length = 0;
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
    const index = stored.findIndex((r) => r.id === ask.reminder.id);
    stored[index] = JSON.parse(JSON.stringify(ask.reminder));
    if (ask.act === 'show') {
      notifications++;
      return { ...stored[index], desktopAlert, desktopId: notifications };
    }
    return stored[index];
  });
});
it('opens the exact due item for review and never acts on a previous snooze alert', async () => {
  stored.push({ ...stored[0]!, id: 'two' });
  await check(now);
  const list = mount(DueList, { attachTo: document.body, props: { home: true } });
  try {
    await openAlert(2, 'done');
    await flushPromises();
    const done = list.findAll('button[data-action="done"]');
    expect(document.activeElement).toBe(done[1]!.element);
    expect(stored.every((item) => item.state === 'due')).toBe(true);
    await later(due.value[1]!, now);
    await check(now + 3600000);
    await openAlert(2, 'done');
    expect(notices.at(-1)?.title).toContain('no longer');
    await openAlert(3, 'snooze');
    await flushPromises();
    expect(document.activeElement).toBe(list.findAll('button[data-action="later"]')[1]!.element);
    expect(stored.every((item) => !('desktopId' in item))).toBe(true);
  } finally {
    list.unmount();
  }
});
it.each([
  ['disabled', 'off'],
  ['unavailable', 'unavailable'],
  ['unknown', 'could not confirm'],
])('reports %s desktop alerts once without putting private details in the notice or status in storage', async (status, words) => {
  desktopAlert = status;
  stored.push({ ...stored[0]!, id: 'two', title: 'Second secret' });
  await Promise.all([check(now), check(now)]);
  expect(notifications).toBe(2);
  expect(due.value).toHaveLength(2);
  expect(notices).toHaveLength(1);
  expect(notices[0]!.text).toContain(words);
  expect(notices[0]!.action?.label).toContain('Home');
  expect(JSON.stringify(notices)).not.toMatch(/Private note|Second secret/);
  await later(due.value[0]!, now);
  expect(stored.every((r) => !('desktopAlert' in r))).toBe(true);
  await check(now + 3600000);
  expect(notifications).toBe(3);
  expect(notices).toHaveLength(2);
});
it('keeps the alert outcome in Due after the notice expires without ringing again', async () => {
  desktopAlert = 'disabled';
  await check(now);
  notices.length = 0;
  await check(now);
  const list = mount(DueList);
  try {
    expect(list.text()).toContain('Desktop alerts were off');
    expect(list.text()).toContain('while QuireHut is running');
    expect(notifications).toBe(1);
    expect(notices).toHaveLength(0);
    await later(due.value[0]!, now);
    expect(list.text()).not.toContain('Desktop alerts');
    desktopAlert = 'unavailable';
    await Promise.all([check(now + 3600000), check(now + 3600000)]);
    expect(list.text()).toContain('unavailable');
    expect(list.text()).not.toContain('alerts were off');
    expect(notifications).toBe(2);
    expect(notices).toHaveLength(1);
  } finally {
    list.unmount();
  }
});
it('drops a hidden notice when a later occurrence was already recorded elsewhere', async () => {
  const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
  stored[0]!.repeat = 'daily';
  await check(now);
  stored[0]!.shown.push('2026-03-31');
  hidden.mockReturnValue(false);
  await check(now + 86400000);
  expect(notifications).toBe(1);
  expect(notices).toHaveLength(0);
  expect(due.value[0]?.shown.at(-1)).toBe('2026-03-31');
});
it('does not claim a desktop alert appeared or retry a saved occurrence after restart', async () => {
  stored[0] = { ...stored[0]!, id: 'reopened', state: 'due', shown: [stored[0]!.date] };
  await check(now);
  const list = mount(DueList, { props: { note: 'note' } });
  try {
    expect(list.text()).toContain('could not confirm');
    expect(notifications).toBe(0);
    expect(notices).toHaveLength(0);
  } finally {
    list.unmount();
  }
});
it('uses a single desktop clock while hidden and stops listening when the view closes', async () => {
  const clockTime = vi.spyOn(Date, 'now').mockReturnValue(now - 2 * 86400000);
  vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
  let tick!: () => void;
  const stop = vi.fn();
  vi.spyOn(bridge, 'onReminderTick').mockImplementation(async (run) => {
    tick = run;
    return stop;
  });
  const clock = mount(ReminderClock);
  try {
    await flushPromises();
    expect(notifications).toBe(0);
    clockTime.mockReturnValue(now);
    tick();
    tick();
    await flushPromises();
    expect(notifications).toBe(1);
    expect(due.value).toHaveLength(1);
  } finally {
    clock.unmount();
  }
  expect(stop).toHaveBeenCalledOnce();
});
it('summarises hidden alerts on return without ringing again or counting finished reminders', async () => {
  vi.spyOn(Date, 'now').mockReturnValue(now);
  const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
  stored.push({ ...stored[0]!, id: 'two' });
  const clock = mount(ReminderClock);
  try {
    await flushPromises();
    expect(notifications).toBe(2);
    expect(notices).toHaveLength(0);
    await finish(due.value[0]!);
    hidden.mockReturnValue(false);
    document.dispatchEvent(new Event('visibilitychange'));
    window.dispatchEvent(new Event('focus'));
    await flushPromises();
    expect(notices.map((n) => n.title)).toEqual(['A reminder is due']);
    expect(notifications).toBe(2);
  } finally {
    clock.unmount();
  }
});
it('keeps the saved state when the broker declines a stale alert', async () => {
  call.mockResolvedValueOnce(structuredClone(stored)).mockResolvedValueOnce(null);
  stored[0]!.state = 'done';
  await check(now);
  expect(alerts.value[0]?.state).toBe('done');
  expect(notices).toHaveLength(0);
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

it.each([
  ['daily', '2026-03-26', [], 4],
  ['weekdays', '2026-03-26', [], 2],
  ['weekdays', '2026-03-26', ['2026-03-26'], 1],
  ['weekdays', '2026-03-28', [], 0],
  ['weekly', '2026-03-02', ['2026-03-09'], 2],
  ['monthly', '2025-12-31', [], 2],
  ['once', '2026-03-26', [], 0],
] as const)(
  'counts earlier missed %s dates since the last alert, including after restart',
  async (repeat, date, shown, count) => {
    stored[0] = { ...stored[0]!, repeat, date, shown: [...shown] };
    await check(now);
    alerts.value = [];
    await check(now);
    expect(notifications).toBe(1);
    expect(missedRepeats(due.value[0]!)).toBe(count);
  },
);
it('shows a repeat that was missed during sleep once, however many clocks notice that the computer is back', async () => {
  stored[0] = { ...stored[0]!, repeat: 'daily', date: '2026-03-20', state: 'waiting', shown: ['2026-03-26'] };
  // The tick, the window and its focus all look at the same moment after four days of sleep.
  await Promise.all([check(now), check(now), check(now + 1000)]);
  await check(now + 30000);
  expect(notifications).toBe(1);
  expect(due.value).toHaveLength(1);
  expect(stored[0]!.shown).toEqual(['2026-03-26', '2026-03-30']);
  expect(missedRepeats(stored[0]!)).toBe(3);
});
