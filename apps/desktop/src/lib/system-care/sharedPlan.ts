import { computed, inject, provide, ref, type InjectionKey } from 'vue';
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
}
export function shareCarePlan(run: ReturnType<typeof useCareRun>, open: () => void) {
  const detailed = ref(false);
  const groups = computed(() => {
    const map = new Map<string, CareGroup>();
    const selected = new Set(run.keys.value);
    for (const { kind, item, safety, allowed } of run.rows.value) {
      if (!allowed) continue;
      const key = kind + '-' + item.source;
      let g = map.get(key);
      if (!g) {
        g = { key, kind, name: item.source, bytes: 0, count: 0, selected: false, picked: 0, ids: [], safety };
        map.set(key, g);
      }
      g.ids.push(item.id);
      g.count++;
      g.bytes += item.bytes;
      if (selected.has(item.id)) g.picked++;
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
  const plan = { run, groups, toggle, add: run.add, amount: run.amount, detailed, review: open };
  provide(shared, plan);
  return plan;
}
const shared: InjectionKey<ReturnType<typeof shareCarePlan>> = Symbol('Care selection');
export function useCarePlan() {
  return inject(shared, undefined);
}
