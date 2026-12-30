import { computed, ref } from 'vue';
import type { Reminder } from '@/bindings/Reminder';
import { call } from '@/lib/bridge';
import { notify, show } from '@/lib/store';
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
type DesktopAlert = 'disabled' | 'unavailable' | 'unknown';
// Keep the outcome in Due after the notice expires, but never save it with a reminder.
const outcomes = new Map<string, { date: string; status: DesktopAlert; pending: boolean; desktopId?: number }>();
export const alertTarget = ref<{ id: string; action: string }>();
// A desktop alert has no title or task details. Review the current row before changing anything.
export function openAlert(desktopId: number, action: string) {
  return serial(async () => {
    await readAlerts();
    const matches = due.value.filter((r) => outcomes.get(r.id)?.desktopId === desktopId);
    if (!Number.isInteger(desktopId) || matches.length !== 1) {
      notify('This alert is no longer current', 'Check Due on Home.');
      return;
    }
    show('home');
    alertTarget.value = { id: matches[0]!.id, action };
  });
}
export function desktopMessage(items: Reminder[]) {
  const results = items.map((r) => outcomes.get(r.id)?.status ?? 'unknown');
  return results.every((status) => status === 'disabled')
    ? 'Desktop alerts were off. Check notification settings on your computer.'
    : results.includes('unavailable') || results.includes('disabled')
      ? 'One or more desktop alerts were unavailable.'
      : 'QuireHut could not confirm whether desktop alerts appeared.';
}
function announce() {
  if (!outcomes.size || document.hidden) return;
  const pending = due.value.filter((r) => outcomes.get(r.id)?.pending);
  if (!pending.length) return;
  for (const outcome of outcomes.values()) outcome.pending = false;
  notify(pending.length === 1 ? 'A reminder is due' : `${pending.length} reminders are due`, desktopMessage(pending), 'info', {
    label: 'View on Home',
    run: () => show('home'),
  });
}
async function readAlerts() {
  const items = ((await call('reminders', { ask: { act: 'list' } })) as Reminder[] | null) ?? [];
  if (outcomes.size) {
    const current = new Map(items.filter((r) => r.state === 'due').map((r) => [r.id, r.shown.at(-1)]));
    for (const [id, outcome] of outcomes) if (current.get(id) !== outcome.date) outcomes.delete(id);
  }
  alerts.value = items;
  return items;
}
async function put(reminder: Reminder, ring = false) {
  // The note may have got its own id while this waited.
  if (reminder.note) reminder = { ...reminder, note: idNow(reminder.note) };
  const reply = (await call('reminders', { ask: { act: ring ? 'show' : 'save', reminder } })) as
    (Reminder & { desktopAlert?: DesktopAlert; desktopId?: number }) | null;
  if (!reply) {
    await readAlerts();
    return;
  }
  // Only the reminder belongs in future save requests, never the desktop's answer.
  const { desktopAlert, desktopId, ...result } = reply;
  if (ring)
    outcomes.set(result.id, {
      date: result.shown.at(-1) ?? result.date,
      status: desktopAlert ?? 'unknown',
      pending: true,
      desktopId,
    });
  else if (result.state !== 'due') outcomes.delete(result.id);
  alerts.value = [result, ...alerts.value.filter((item) => item.id !== reminder.id)];
}
export function check(now = Date.now()) {
  return serial(async () => {
    const items = await readAlerts();
    try {
      for (const r of items) {
        if (r.state === 'done') continue;
        const returning = r.laterUntil !== null && r.laterUntil <= now;
        const date = dueDate(r, now);
        if (date || returning)
          await put({ ...r, state: 'due', laterUntil: null, shown: date ? [...r.shown.slice(-399), date] : r.shown }, true);
      }
    } finally {
      announce();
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
export function upcomingDates(r: Pick<Reminder, 'date' | 'time' | 'repeat' | 'zone'>, now = Date.now()) {
  const today = localDate(now, r.zone);
  // nextDates starts strictly after its second argument. Include today only if the time is still ahead.
  const after = scheduled(r, today) > now ? new Date(Date.parse(today) - 86400000).toISOString().slice(0, 10) : today;
  return nextDates(r, after);
}
/** Count skipped dates, not hours asleep. The latest date already has its own row in Due. */
export function missedRepeats(r: Reminder) {
  const last = r.shown.at(-1),
    previous = r.shown.at(-2);
  if (!last || r.repeat === 'once') return 0;
  const start = new Date(previous ?? r.date),
    end = new Date(last);
  const days = (end.getTime() - start.getTime()) / 86400000;
  if (!(days > 0)) return 0;
  let count = days;
  if (r.repeat === 'monthly')
    count = 12 * (end.getUTCFullYear() - start.getUTCFullYear()) + end.getUTCMonth() - start.getUTCMonth();
  if (r.repeat === 'weekly') count = Math.floor(days / 7);
  if (r.repeat === 'weekdays') {
    count = Math.floor(days / 7) * 5;
    for (let i = 0; i < days % 7; i++) if ((start.getUTCDay() + 6 + i) % 7 < 5) count++;
  }
  return Math.max(0, count - Number(!!previous));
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
