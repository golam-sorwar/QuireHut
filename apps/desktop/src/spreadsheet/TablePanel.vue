<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import type { MenuEntry } from '@/components/work/action';
import DropMenu from '@/components/work/DropMenu.vue';
import SidePanel from '@/components/work/SidePanel.vue';
import { columnName } from '@/components/grid/grid';
import type { Area, SheetTable, TableLook, Tone } from './aside';
/** Makes a table of cells and changes it. Every choice is written into the workbook at once and can be undone. */
const props = defineProps<{
  address: string;
  area: Area;
  busy: boolean;
  tables?: { list: SheetTable[]; looks: TableLook[] };
  types: (table: SheetTable, column: number) => MenuEntry[];
}>();
type Wish = { name?: string; look?: string; bands?: boolean; first?: boolean; last?: boolean };
const emit = defineEmits<{
  close: [];
  make: [wish: Wish];
  change: [name: string, step: { wish?: Wish; area?: Area }];
  remove: [name: string];
  filter: [table: SheetTable, column: number];
}>();
const table = computed(() =>
  props.tables?.list.find(({ area: [a, b, c, d] }) => {
    const [row, column] = props.area;
    return row >= a && row <= c && column >= b && column <= d;
  }),
);
const name = ref(''),
  look = ref('TableStyleMedium2');
watch(
  table,
  (t) => {
    name.value = t?.name ?? '';
    if (t) look.value = t.look;
  },
  { immediate: true },
);
const cells = ([a, b, c, d]: Area) => `${columnName(b)}${a}:${columnName(d)}${c}`;
const kinds = ['Light', 'Medium', 'Strong', 'Dark'];
const groups = computed(() => kinds.map((kind, i) => ({ kind, looks: (props.tables?.looks ?? []).slice(i * 7, i * 7 + 7) })));
const paint = (t: Tone) => ({ background: t.fill ?? '#ffffff' });
function choose(next: string) {
  if (!table.value) look.value = next;
  else if (next !== table.value.look) emit('change', table.value.name, { wish: { look: next } });
}
const now = computed(() => table.value?.look ?? look.value);
/** Whether the selected cells would be another size for this table. */
const other = computed(() => {
  const t = table.value;
  if (!t || t.linked || t.totals || !t.headings) return false;
  const [a, , c] = props.area;
  return a === t.area[0] && c > a && cells(props.area) !== cells(t.area);
});
const marks = [
  ['bands', 'Every second row in colour'],
  ['first', 'First column in bold'],
  ['last', 'Last column in bold'],
] as const;
function rename() {
  const next = name.value.trim();
  if (table.value && next && next !== table.value.name) emit('change', table.value.name, { wish: { name: next } });
}
</script>
<template>
  <SidePanel size="sheet" title="Table" @close="emit('close')">
    <fieldset :disabled="busy" class="stack">
      <legend>{{ table ? cells(table.area) : address }}</legend>
      <form v-if="table" class="row" @submit.prevent="rename">
        <label class="stack grow">Name<input class="input" required maxlength="64" v-model="name" /></label>
        <button class="btn" :disabled="!name.trim() || name.trim() === table.name">
          <AppIcon name="pen" :size="16" />Rename
        </button>
      </form>
      <form v-else class="stack" @submit.prevent="emit('make', { look, ...(name.trim() ? { name: name.trim() } : {}) })">
        <p class="hint">
          The first row becomes the headings. With one cell selected, the table takes in the filled cells around it.
        </p>
        <label class="stack">Name<input class="input" maxlength="64" placeholder="Table1" v-model="name" /></label>
        <button class="btn primary" :disabled="!address"><AppIcon name="table" :size="16" />Make table</button>
      </form>
      <h3>Look</h3>
      <div role="group" aria-label="Look" class="stack">
        <div v-for="g in groups" :key="g.kind" class="looks">
          <button
            v-for="(l, i) in g.looks"
            :key="l.name"
            type="button"
            class="look"
            :aria-label="`${g.kind} ${i + 1}`"
            :title="`${g.kind} ${i + 1}`"
            :aria-pressed="now === l.name"
            @click="choose(l.name)"
          >
            <i :style="{ ...paint(l.head), borderColor: l.head.fill ?? '#7f7f7f' }" /><i :style="paint(l.bands[0])" /><i
              :style="paint(l.bands[1])"
            /><i :style="paint(l.bands[0])" />
          </button>
        </div>
        <button type="button" class="btn quiet" :aria-pressed="!now" @click="choose('')">No colours</button>
      </div>
      <template v-if="table">
        <label v-for="[key, label] in marks" :key="key" class="row"
          ><input
            type="checkbox"
            :checked="table[key]"
            @change="emit('change', table!.name, { wish: { [key]: ($event.target as HTMLInputElement).checked } })"
          />{{ label }}</label
        >
        <h3>Columns</h3>
        <ul>
          <li v-for="(column, i) in table.columns" :key="column" class="row">
            <span class="grow clip" :title="column">{{ column }}</span>
            <DropMenu :label="`What ${column} holds`" icon="hash" :items="types(table, i)" />
            <button
              type="button"
              class="icon-btn"
              :aria-label="`Filter by ${column}`"
              :title="`Filter by ${column}`"
              @click="emit('filter', table, i)"
            >
              <AppIcon name="filter" :size="16" />
            </button>
          </li>
        </ul>
        <h3>Size</h3>
        <p class="hint">
          {{
            table.totals
              ? 'This table has a row of totals. Change its size in Excel.'
              : 'Select the cells the table should have, from its heading row down, and use them here.'
          }}
        </p>
        <button v-if="!table.totals" class="btn" type="button" :disabled="!other" @click="emit('change', table.name, { area })">
          <AppIcon name="table" :size="16" />{{ other ? `Change to ${cells(area)}` : 'Use the selected cells' }}
        </button>
        <button class="btn" type="button" @click="emit('remove', table.name)">
          <AppIcon name="close" :size="16" />Make ordinary cells
        </button>
        <p class="hint">
          Contents and own formats stay. The colours of the table go<template v-if="table.slicers"
            >, and so do its slicers from Excel</template
          >.<template v-if="table.linked"> The link to its source goes too, so Excel no longer refreshes the cells.</template>
        </p>
      </template>
    </fieldset>
  </SidePanel>
</template>
<style scoped>
fieldset {
  min-width: 0;
  border: 0;
  padding: 0;
}
legend {
  font-weight: 600;
  margin-bottom: 8px;
}
form.row {
  align-items: end;
}
h3 {
  font-size: 13px;
  margin: 8px 0 0;
}
.looks {
  display: grid;
  grid-template-columns: repeat(7, minmax(0, 1fr));
  gap: 8px;
}
.look {
  display: grid;
  height: 34px;
  padding: 2px;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: #ffffff;
  cursor: pointer;
  overflow: hidden;
}
.look i:first-child {
  border-bottom: 1px solid;
}
.look[aria-pressed='true'] {
  outline: 2px solid var(--action);
  outline-offset: 1px;
}
.look:disabled {
  cursor: default;
  opacity: 0.6;
}
li + li {
  border-top: 1px solid var(--line);
}
.btn[aria-pressed='true'] {
  color: var(--accent);
  background: var(--panel);
  box-shadow: var(--shadow-1);
}
ul {
  list-style: none;
  margin: 0;
  padding: 0;
}
</style>
