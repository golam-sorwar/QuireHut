import { computed, ref } from 'vue';
import type { Reminder } from '@/bindings/Reminder';
import { call } from '@/lib/bridge';
import { dueDate } from '../dates';

export const alerts = ref<Reminder[]>([]);
export const due = computed(() => alerts.value.filter((r) => r.state === 'due'));
let queue: Promise<unknown> = Promise.resolve();
function serial(task: () => Promise<void>) {
  const result = queue.then(task);
  queue = result.catch(() => {});
  return result;
}
async function put(reminder: Reminder, show = false) {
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
export function saveReminder(r: Reminder) {
  return serial(() => put(r)).then(() => check());
}
export function finish(r: Reminder) {
  return serial(() => put({ ...r, state: r.repeat === 'once' ? 'done' : 'waiting', laterUntil: null }));
}
export function later(r: Reminder, now = Date.now()) {
  return serial(() => put({ ...r, state: 'waiting', laterUntil: now + 3600000 }));
}
