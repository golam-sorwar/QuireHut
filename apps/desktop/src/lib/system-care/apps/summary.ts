import type { AppsInventory } from '@/bindings/AppsInventory';
import type { AppObservation } from '@/bindings/AppObservation';
import type { AppLocation } from '@/bindings/AppLocation';

export function appIdentity(item: AppObservation) {
  return item.identity || item.token;
}
export function builtIn(item: AppObservation, source: AppLocation) {
  return item.category === 'system' || ['System applications', 'Utilities'].includes(source.label);
}
export function sourceGap(source: AppLocation) {
  return source.state === 'limited' || source.state === 'unavailable' || source.skipped > 0;
}
export function appSummary(inventory?: AppsInventory | null) {
  const sources = inventory?.sources ?? [];
  const apps = new Set<string>(),
    system = new Set<string>();
  let startup = 0,
    loginUnknown = 0,
    background = 0;
  let appGaps = 0,
    loginGaps = 0;
  for (const source of sources) {
    if (source.kind === 'app') {
      if (sourceGap(source)) appGaps++;
      for (const row of source.entries) {
        if (row.category === 'helper' || !row.name) continue;
        (builtIn(row, source) ? system : apps).add(appIdentity(row));
      }
    }
    if (source.kind === 'startup') {
      if (sourceGap(source)) loginGaps++;
      for (const row of source.entries) {
        startup++;
        if (!row.login) loginUnknown++;
      }
    }
    if (source.kind === 'background' && source.label !== 'Services and drivers') background += source.entries.length;
  }
  return { apps: apps.size, system: system.size, startup, background, appGaps, loginGaps, loginUnknown };
}
