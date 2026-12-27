<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue';
import SidePanel from '@/components/work/SidePanel.vue';
import AppIcon from '@/components/AppIcon.vue';
import { columnName } from '@/components/grid/grid';
import type { SheetView } from './view';
import { forSheet, keep, numberValue, type Condition } from './filter';
import { sortRows } from './sort';

const props = defineProps<{ view: SheetView }>();
const column = ref(1);
const fresh = (): Condition => ({ op: 'value', value: '', end: '' });
const condition = ref(fresh());
const search = ref('');
let state = forSheet(props.view);
const heading = (c: number) => props.view.text(props.view.heading, c) || columnName(c);
const open = computed(() => props.view.panel === 'filter');
const values = computed(() => {
  const v = props.view;
  const list = new Set<string>();
  for (const row of v.allRows) {
    if (row <= v.heading) continue;
    const value = v.text(row, column.value);
    if (value) list.add(value);
  }
  return [...list];
});
const choices = computed(() => {
  const needle = search.value.toLowerCase();
  return values.value.filter((text) => !needle || text.toLowerCase().includes(needle)).slice(0, 100);
});
const ready = computed(() => {
  const { op, value, end } = condition.value;
  if (op === 'empty') return true;
  if (!value) return false;
  if (op === 'larger' || op === 'smaller') return numberValue(value) !== null;
  if (op === 'dates') return !!end && value <= end;
  return true;
});
function reset() {
  const item = state.active.get(column.value);
  condition.value = item ? { ...item } : fresh();
  search.value = '';
}
watch([open, () => props.view.selection.firstColumn], () => {
  if (!open.value) return;
  column.value = props.view.columns[props.view.selection.firstColumn - 1] ?? 1;
  reset();
});
watch(column, reset);
function describe(rule: Condition) {
  const { op, value, end } = rule;
  if (op === 'dates') return 'between ' + value + ' and ' + end;
  if (op === 'empty') return 'is empty';
  return { value: 'is', contains: 'contains', larger: 'is larger than', smaller: 'is smaller than' }[op] + ' ' + value;
}
function update() {
  const v = props.view;
  const order = v.table?.dateConvention ?? v.sheet.dateConvention;
  const checks = [...state.active];
  const sorting = state.sorting;
  if (!checks.length && !sorting) v.order = null;
  else {
    const before: number[] = [],
      rows: number[] = [];
    for (const row of v.allRows) {
      if (row <= v.heading) before.push(row);
      else if (checks.every(([c, rule]) => keep(v.cell(row, c), rule, order))) rows.push(row);
    }
    v.order = before.concat(sorting ? sortRows(v, rows, sorting.column, sorting.descending) : rows);
  }
  v.filter = checks.length
    ? {
        label: 'Filter: ' + checks.map(([c, rule]) => heading(c) + ' ' + describe(rule)).join(' · ') + '.',
        clear: () => {
          state.active.clear();
          reset();
          update();
          focus();
        },
      }
    : null;
  v.sort = sorting
    ? {
        label: heading(sorting.column) + (sorting.descending ? ' descending' : ' ascending'),
        clear: () => {
          state.sorting = null;
          update();
          focus();
        },
      }
    : null;
}
function focus() {
  props.view.panel = null;
  nextTick(() => props.view.grid?.focus());
}
function apply() {
  if (!ready.value) return;
  state.active.set(column.value, { ...condition.value });
  update();
  focus();
}
function sort(descending: boolean) {
  state.sorting = { column: column.value, descending };
  update();
  focus();
}
watch(
  () => props.view,
  (view) => {
    state = forSheet(view);
    reset();
    if (state.sorting || state.active.size) update();
  },
  { immediate: true },
);
watch([() => props.view.table, () => props.view.heading], () => {
  const existing = new Set(props.view.columns);
  for (const c of state.active.keys()) if (!existing.has(c)) state.active.delete(c);
  if (state.sorting && !existing.has(state.sorting.column)) state.sorting = null;
  update();
});
</script>
<template>
  <SidePanel v-if="open" title="Filter and sort" @close="view.panel = null">
    <form v-if="view.columns.length" class="stack" @submit.prevent="apply">
      <label class="stack"
        >Column<select aria-label="Column" class="select" v-model="column">
          <option v-for="c in view.columns" :key="c" :value="c">{{ columnName(c) }} · {{ heading(c) }}</option>
        </select></label
      >
      <label class="stack"
        >Show rows<select
          aria-label="Show rows"
          class="select"
          v-model="condition.op"
          @change="
            condition.value = '';
            condition.end = '';
            search = '';
          "
        >
          <option value="value">Is one of the values</option>
          <option value="contains">Contains</option>
          <option value="larger">Larger than</option>
          <option value="smaller">Smaller than</option>
          <option value="dates">Between dates</option>
          <option value="empty">Is empty</option>
        </select></label
      >
      <template v-if="condition.op === 'value'">
        <input
          v-if="values.length > 100"
          class="input"
          type="search"
          v-model="search"
          aria-label="Search values"
          placeholder="Search values"
          @input="condition.value = ''"
        />
        <label class="stack"
          >Value<select aria-label="Value" class="select" v-model="condition.value">
            <option value="" disabled>{{ choices.length ? 'Choose a value' : 'No values' }}</option>
            <option v-if="condition.value && !choices.includes(condition.value)" :value="condition.value">
              {{ condition.value }}
            </option>
            <option v-for="value in choices" :key="value" :value="value">{{ value }}</option>
          </select></label
        >
      </template>
      <template v-else-if="condition.op === 'dates'">
        <label class="stack">From<input type="date" class="input" v-model="condition.value" /></label>
        <label class="stack">Through<input type="date" class="input" v-model="condition.end" :min="condition.value" /></label>
      </template>
      <label v-else-if="condition.op !== 'empty'" class="stack"
        >{{ condition.op === 'contains' ? 'Text' : 'Number' }}<input class="input" v-model="condition.value"
      /></label>
      <button class="btn" type="submit" :disabled="!ready">Apply filter</button>
      <h3>Sort this view</h3>
      <div class="row wrap">
        <button type="button" class="btn grow" @click="sort(false)"><AppIcon name="up" :size="16" />Ascending</button>
        <button type="button" class="btn grow" @click="sort(true)"><AppIcon name="down" :size="16" />Descending</button>
      </div>
    </form>
    <p v-else>This sheet has no columns. Choose another sheet.</p>
  </SidePanel>
</template>
<style scoped>
label.stack {
  gap: 4px;
}
h3 {
  border-top: 1px solid var(--line);
  padding-top: 12px;
}
.row button {
  padding: 0 8px;
  font-size: 13px;
}
</style>
