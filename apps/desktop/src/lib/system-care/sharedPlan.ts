import { computed, inject, provide, ref, type InjectionKey } from 'vue';
import type { CareItem } from '@/bindings/CareItem';
import { type useCareRun } from './careRun';
import type { PlanKind, Safety } from './check';
export interface CareGroup {
  key: string;
  name: string;
  kind: PlanKind;
  count: number;
  bytes: number;
  selected: boolean;
  picked: number;
  ids: string[];
  safety: Safety;
  reviewGroup?: NonNullable<CareItem['decision']>['group'];
  area?: string;
}
export function shareCarePlan(run: ReturnType<typeof useCareRun>, open: () => void) {
  const detailed = ref(false);
  const selected = computed(() => new Set(run.keys.value));
  // Space Map shows every group, even when Overview is reviewing just one area.
  const amount = computed(() =>
    run.rows.value.reduce((sum, { allowed, item }) => sum + (allowed && selected.value.has(item.id) ? item.bytes : 0), 0),
  );
  const groups = computed(() => {
    const map = new Map<string, CareGroup>();
    for (const { kind, item, safety, allowed } of run.rows.value) {
      if (!allowed) continue;
      const key = kind + '-' + item.source;
      const reviewGroup = item.decision?.group;
      const area = item.decision?.area;
      let g = map.get(key);
      if (!g) {
        g = { key, kind, name: item.source, bytes: 0, count: 0, selected: false, picked: 0, ids: [], safety, reviewGroup, area };
        map.set(key, g);
      } else if (g.area !== area || g.reviewGroup !== reviewGroup || g.safety !== safety) {
        // Never infer a decision for the rest of a source from its first file.
        g.area = undefined;
        g.reviewGroup = undefined;
      }
      g.ids.push(item.id);
      g.count++;
      g.bytes += item.bytes;
      if (selected.value.has(item.id)) g.picked++;
      g.selected = g.picked === g.count;
    }
    return [...map.values()].sort((a, b) => b.bytes - a.bytes);
  });
  function toggle(key: string) {
    const group = groups.value.find((g) => g.key === key);
    if (!group || !['results', 'review'].includes(run.stage.value)) return;
    const keys = new Set(run.keys.value);
    for (const id of group.ids)
      if (group.selected) keys.delete(id);
      else keys.add(id);
    run.keys.value = [...keys];
  }
  function review(ids?: string[]) {
    if (!['results', 'review'].includes(run.stage.value)) return;
    if (ids !== undefined) {
      if (!Array.isArray(ids) || !ids.length) return;
      // The review renders whole groups. A stale or partial scope could hide selected files.
      const scope = new Set(ids);
      let area: string | undefined;
      let count = 0;
      for (const g of groups.value) {
        if (!g.ids.every((id) => scope.has(id))) continue;
        if (!g.reviewGroup || g.reviewGroup === 'other' || !g.area || (area && g.area !== area)) return;
        area = g.area;
        count += g.count;
      }
      if (count !== ids.length) return;
    }
    // A narrower view must not tick files or clear choices made in another room.
    run.reviewScope.value = ids ?? null;
    open();
  }
  const plan = { run, groups, toggle, add: run.add, amount, detailed, review };
  provide(shared, plan);
  return plan;
}
const shared: InjectionKey<ReturnType<typeof shareCarePlan>> = Symbol('Care selection');
export function useCarePlan() {
  return inject(shared, undefined);
}
