import { computed, ref } from 'vue';
import type { Reminder } from '@/bindings/Reminder';
import { call } from '@/lib/bridge';
import { followIds, idNow } from '../notebook';
import { dueDate, localDate, nextDates, scheduled } from '../dates';

export const alerts = ref<Reminder[]>([]);
export const due = computed(() => alerts.value.filter((r) => r.state === 'due'));
let queue: Promise<unknown> = Promise.resolve();
function serial(task: () => Promise<void>) {
  const result = queue.then(task);
  queue = result.catch(() => {});
  return result;
}
followIds((from, to) => {
  alerts.value = alerts.value.map((r) => (r.note === from ? { ...r, note: to } : r));
});
async function put(reminder: Reminder, show = false) {
  // The note may have got its own id while this waited.
  if (reminder.note) reminder = { ...reminder, note: idNow(reminder.note) };
  const result = (await call('reminders', { ask: { act: show ? 'show' : 'save', reminder } })) as Reminder;
  alerts.value = [result, ...alerts.value.filter((item) => item.id !== reminder.id)];
}
export function check(now = Date.now()) {
  return serial(async () => {
    const items = (await call('reminders', { ask: { act: 'list' } })) as Reminder[] | null;
    alerts.value = items ?? [];
    for (const r of items ?? []) {
      if (r.state === 'done') continue;
      const returning = r.laterUntil !== null && r.laterUntil <= now;
      const date = dueDate(r, now);
      if (date || returning)
        await put({ ...r, state: 'due', laterUntil: null, shown: date ? [...r.shown.slice(-399), date] : r.shown }, true);
    }
  });
}
/** Set once a reminder with a time was saved, which is when it matters that QuireHut runs. */
export const firstTimed = ref(false);
export function saveReminder(r: Reminder) {
  return serial(() => {
    // The clock may have advanced, or the user may have picked Later, since the dialog opened.
    const current = alerts.value.find((item) => item.id === r.id);
    if (
      current &&
      current.date === r.date &&
      (current.time ?? '09:00') === (r.time ?? '09:00') &&
      current.zone === r.zone &&
      current.repeat === r.repeat
    )
      return put({ ...current, title: r.title, time: r.time, place: r.place });
    return put({ ...r, state: 'waiting', laterUntil: null, shown: [] });
  }).then(() => {
    if (r.time) firstTimed.value = true;
    return check();
  });
}
export function upcomingDates(r: Reminder, now = Date.now()) {
  const today = localDate(now, r.zone);
  // nextDates starts strictly after its second argument. Include today only if the time is still ahead.
  const after = scheduled(r, today) > now ? new Date(Date.parse(today) - 86400000).toISOString().slice(0, 10) : today;
  return nextDates(r, after);
}
export function finish(r: Reminder) {
  return serial(() => put({ ...r, state: r.repeat === 'once' ? 'done' : 'waiting', laterUntil: null }));
}
/** Ends a reminder for good, also one that repeats. */
export const end = (r: Reminder) => serial(() => put({ ...r, state: 'done', laterUntil: null }));
/**
 * A task without its date has nothing to ring for. Its reminder counts as done until the line gets a date again. A time
 * for Later that is long over tells it from one that was finished.
 */
export const rest = (r: Reminder) => serial(() => put({ ...r, state: 'done', laterUntil: 0 }));
export const resting = (r: Reminder) => r.state === 'done' && r.laterUntil === 0;
/** Takes back that a reminder was done. One that already showed itself is due again. */
export function reopen(r: Reminder) {
  const state = r.repeat === 'once' && r.shown.length ? 'due' : 'waiting';
  return serial(() => put({ ...r, state, laterUntil: null })).then(() => check());
}
/** Shows a reminder again after some minutes. One hour is what most people mean. */
export function later(r: Reminder, now = Date.now(), minutes = 60) {
  return serial(() => put({ ...r, state: 'waiting', laterUntil: now + minutes * 60000 }));
}
/** Shows it again the next day at its own time. */
export function tomorrow(r: Reminder, now = Date.now()) {
  const next = new Date(Date.parse(localDate(now, r.zone)) + 86400000).toISOString().slice(0, 10);
  return serial(() => put({ ...r, state: 'waiting', laterUntil: scheduled(r, next) }));
}
