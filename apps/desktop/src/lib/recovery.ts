/** Work that is only settings in the page, kept so that it comes back if QuireHut ends unexpectedly. */
import { onUnmounted, ref, watch } from 'vue';
import type { PageWork } from '@/bindings/PageWork';
import type { WorkKept } from '@/bindings/WorkKept';
import { call } from './bridge';
import { settings } from './store';

/** What is kept is untrusted when it is read again: another program may have written it. */
export type Check = (v: unknown) => boolean;
export const record = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
export const flag: Check = (v) => typeof v === 'boolean';
/** Refuses what is not a number, too. */
export const number =
  (least = -1e9, most = 1e9): Check =>
  (v) =>
    typeof v === 'number' && v >= least && v <= most;
export const whole = (least: number, most: number): Check => {
  const inside = number(least, most);
  return (v) => Number.isInteger(v) && inside(v);
};
export const text =
  (most = 100_000): Check =>
  (v) =>
    typeof v === 'string' && v.length <= most;
export const one = (...of: string[]): Check => {
  const all = new Set<unknown>(of);
  return (v) => all.has(v);
};
export const list =
  (check: Check, most: number, least = 0): Check =>
  (v) =>
    Array.isArray(v) && v.length >= least && v.length <= most && v.every(check);
export const maybe =
  (check: Check): Check =>
  (v) =>
    v === null || check(v);
/** Exactly these entries. One that is not known may belong to a newer version, so nothing is guessed. */
export const shape = (checks: Record<string, Check>): Check => {
  const names = Object.keys(checks);
  return (v) =>
    record(v) && Object.keys(v).length === names.length && names.every((n) => Object.hasOwn(v, n) && checks[n]!(v[n]));
};
/** Any of these entries, and no others. */
export const some =
  (checks: Record<string, Check>): Check =>
  (v) =>
    record(v) && Object.entries(v).every(([n, x]) => Object.hasOwn(checks, n) && checks[n]!(x));

/** The same limit as in the broker, so that settings which are too large are not sent there. */
const MOST = 2 << 20;

export interface Unkept {
  why: Exclude<WorkKept, 'kept' | 'off'> | 'failed';
  /** An earlier state of the same work would still come back. */
  earlier: boolean;
}
const reasons: Record<Unkept['why'], string> = {
  'no-file': 'These changes can’t come back after a crash, because they use a file that hasn’t been saved yet.',
  protected: 'Changes to a protected file can’t come back after a crash.',
  changed: 'The file changed on disk, so these changes can’t come back after a crash.',
  'too-large': 'These changes are too large to come back after a crash.',
  failed: 'These changes couldn’t be kept, so they can’t come back after a crash.',
};
/** What the person should know when their work would not come back. */
export const unkeptSays = (u: Unkept): string =>
  u.why === 'changed'
    ? reasons.changed
    : `${reasons[u.why]} ${u.earlier ? 'Only an earlier state would. ' : ''}Save the result to keep them.`;

/**
 * Keeps the newest state shortly after each change, one at a time. `state` gives nothing while there is no document,
 * and no work when everything is saved or undone. `work` gives null when the settings could not be read back.
 */
export function useRecovery(state: () => { session: string; work: (() => PageWork | null) | null } | null) {
  const unkept = ref<Unkept | null>(null);
  let timer = 0,
    sending = false,
    again = false,
    alive = true,
    from = '',
    held = '';
  async function send(): Promise<void> {
    if (sending) {
      again = true;
      return;
    }
    sending = true;
    do {
      again = false;
      const now = state();
      if (!now || !settings.keepUnsaved) {
        unkept.value = null;
        held = '';
        continue;
      }
      const { session, work } = now,
        earlier = () => held === session || !!from;
      // Nothing was kept, so there is nothing to take away.
      if (!work && !earlier()) {
        unkept.value = null;
        continue;
      }
      let answer: WorkKept | 'failed';
      try {
        const ask = work && work();
        if (work && !ask) answer = 'failed';
        else if (ask && ask.data.length > MOST) answer = 'too-large';
        else answer = await call('keepWork', { session, work: ask ?? undefined, from: from || undefined });
      } catch {
        answer = 'failed';
      }
      if (!alive || state()?.session !== session) continue;
      if (answer === 'kept') {
        held = work ? session : '';
        from = '';
      } else if (answer === 'off') held = '';
      unkept.value = answer === 'kept' || answer === 'off' ? null : { why: answer, earlier: earlier() };
    } while (again && alive);
    sending = false;
  }
  const touch = () => {
    clearTimeout(timer);
    timer = window.setTimeout(() => void send(), 400);
  };
  // Turning the setting off cleared everything, so turning it on begins with the work as it is now.
  watch(() => settings.keepUnsaved, touch);
  onUnmounted(() => {
    alive = false;
    clearTimeout(timer);
    // Closed before the work was kept again, so the entry it came from would be offered once more.
    if (from && !sending) void call('forgetUnsaved', { id: from }).catch(() => undefined);
  });
  return {
    unkept,
    touch,
    /** This work came back from a kept entry, which goes once the work is kept again. */
    cameFrom: (id: string) => {
      from = id;
      touch();
    },
  };
}
