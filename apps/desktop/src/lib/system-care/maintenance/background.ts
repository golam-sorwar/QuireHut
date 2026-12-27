import { shallowRef } from 'vue';
import type { CareMonitorStatus } from '@/bindings/CareMonitorStatus';
import { call } from '@/lib/bridge';

// Commands and application events can arrive out of order. All tabs share one broker schedule.
export const background = shallowRef<CareMonitorStatus | null>(null);
export function acceptMonitor(value: CareMonitorStatus) {
  if (!value || !Number.isSafeInteger(value.revision) || (background.value && value.revision <= background.value.revision))
    return false;
  background.value = value;
  return true;
}

export async function loadMonitor() {
  try {
    acceptMonitor(await call('careMonitor'));
    return !!background.value;
  } catch {
    return false;
  }
}
