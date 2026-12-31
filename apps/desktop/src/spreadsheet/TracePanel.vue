<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { SheetCell } from '@/bindings/SheetCell';
import SidePanel from '@/components/work/SidePanel.vue';
import { plural } from '@/lib/format';
import { useVisible } from '@/lib/shortcuts';
import { area } from './figure';
import { explained, helpFor } from './functions';
import { reason } from './read';
import type { SheetTab } from './tabs';
import {
  dependents,
  numberOf,
  type precedents,
  type ReadInputs,
  type Scan,
  sheetTarget,
  steps,
  traceInputs,
  type Uses,
} from './trace';

const props = defineProps<{
  /** The selected cells by their addresses in the file. */
  address: string;
  cell?: SheetCell;
  sheet: string;
  tabs: SheetTab[];
  trace: ReturnType<typeof precedents>;
  /** Another object means that the sheet or its view is another one. */
  scope: object;
  inputs: ReadInputs;
  scan?: Scan;
  busy: boolean;
  waiting?: number;
}>();
const emit = defineEmits<{ close: []; visit: [target: string] }>();
const formula = computed(() => (props.cell?.formula ? '=' + props.cell.formula.replace(/^=/, '') : ''));
const help = computed(() => helpFor(/^=[a-z.]+\(/i.exec(formula.value)?.[0] ?? ''));
const start = computed(() => props.address.split(':')[0]!);
const visible = useVisible();
const result = shallowRef<Uses>(),
  scanning = ref(false),
  now = ref({ checked: 0, sheet: 1, sheets: 0 }),
  message = ref('');
let run = 0;
function reset() {
  run++;
  scanning.value = false;
  now.value = { checked: 0, sheet: 1, sheets: 0 };
  result.value = undefined;
  message.value = '';
}
watch([visible, () => props.address, () => props.sheet, () => props.cell, () => props.scope, () => props.busy], reset);
onBeforeUnmount(reset);
/** A sheet by the name it is shown with. */
const tabOf = (source: string) => props.tabs.find((t) => t.source === source);
const shownAs = (source: string) => tabOf(source)?.name ?? source;
const names = (list: string[]) => list.map((s) => `“${shownAs(s)}”`).join(', ');
async function findUses() {
  if (scanning.value) {
    reset();
    message.value = 'Stopped checking.';
    return;
  }
  if (!props.scan || !props.cell || props.busy || !visible.value) return;
  reset();
  const id = run;
  scanning.value = true;
  try {
    const found = await dependents(start.value, props.scan, (at) => {
      if (id !== run) return false;
      now.value = at;
      return true;
    });
    if (id === run) result.value = found;
  } catch (e) {
    if (id === run) message.value = reason(e);
  } finally {
    if (id === run) scanning.value = false;
  }
}
const lines = ref<string[]>(),
  problem = ref('');
watch(
  [() => props.trace, () => props.cell, () => props.scope, () => props.busy, () => props.waiting, start],
  async ([info, cell, , busy, waiting], _, cleanup) => {
    let current = true;
    cleanup(() => {
      current = false;
    });
    lines.value = undefined;
    problem.value = '';
    if (!info || !cell || busy) return;
    if (waiting || cell.doubtful) {
      problem.value = waiting
        ? 'Calculate the workbook before checking steps.'
        : 'The result is unconfirmed. Steps are unavailable.';
      return;
    }
    const expected = numberOf(cell);
    if (expected === undefined) {
      problem.value = explained(cell.text) ?? 'Steps need a numeric result.';
      return;
    }
    const here = area(start.value);
    if (
      !here ||
      info.inputs.some(
        ({ local, box }) =>
          local &&
          here.firstRow >= box.firstRow &&
          here.firstRow <= box.lastRow &&
          here.firstColumn >= box.firstColumn &&
          here.firstColumn <= box.lastColumn,
      )
    ) {
      problem.value = !here ? 'Select a single formula cell.' : 'This formula includes its own cell. Check its references.';
      return;
    }
    try {
      const values = await traceInputs(info.inputs, props.inputs);
      if (current) lines.value = steps(info, values, expected);
    } catch (e) {
      if (current) problem.value = reason(e);
    }
  },
  { immediate: true },
);
</script>

<template>
  <SidePanel size="sheet" title="Trace formula" @close="emit('close')">
    <div class="stack">
      <p v-if="busy || !cell" role="status">Waiting for the cell…</p>
      <strong v-else>{{ start }} · {{ sheet }}</strong>
      <template v-if="cell && !busy && formula">
        <code>{{ formula }}</code>
        <p v-if="help">{{ help.name }} · {{ help.use }}</p>
        <p v-if="cell.text">{{ cell.doubtful || waiting ? 'Saved result' : 'Result' }}: {{ cell.text }}</p>
        <p v-else>No result to show.</p>
        <h3>What feeds this cell</h3>
        <p v-if="!trace">This reference style cannot be traced, or the formula is longer than 1,024 characters.</p>
        <template v-else>
          <p>Direct cell references only. Names and calculated addresses are not followed. A range opens at its top left.</p>
          <p v-if="!trace.inputs.length">No direct cell references found.</p>
          <template v-for="input in trace.inputs" :key="input.text">
            <button v-if="input.target" class="btn" @click="emit('visit', input.target)">
              {{ input.text }}{{ tabOf(input.source!)?.hidden ? ' · Hidden sheet' : '' }}
            </button>
            <p v-else>{{ input.text }} · Sheet unavailable</p>
          </template>
          <h3>Step by step</h3>
          <p v-if="problem" role="status">{{ problem }}</p>
          <p v-else-if="!lines" role="status">Reading inputs…</p>
          <template v-else>
            <ol v-if="lines.length" class="stack">
              <li v-for="(line, i) in lines" :key="i">
                <code>{{ line }}</code>
              </li>
            </ol>
            <p role="status">Matches the workbook value: {{ cell.raw }}.</p>
          </template>
        </template>
      </template>
      <template v-if="cell && !busy && scan">
        <h3>What uses this cell</h3>
        <p>
          Every sheet is searched, with hidden cells and names that stand for cells. Addresses that a formula calculates are not
          followed.
        </p>
        <p v-if="address.includes(':') || !area(address)">Select one cell to find formulas that use it.</p>
        <template v-else>
          <button class="btn" @click="findUses">{{ scanning ? 'Stop checking' : `Find formulas that use ${start}` }}</button>
          <p v-if="scanning" role="status">
            Checking{{ now.sheets > 1 ? ` sheet ${now.sheet} of ${now.sheets}` : '' }}… {{ plural(now.checked, 'formula') }}
          </p>
          <p v-else-if="message" role="status">{{ message }}</p>
          <template v-else-if="result">
            <div role="status">
              <strong v-if="result.limited.length || result.skipped || result.unread.length">Partial results.</strong>
              <p>Checked {{ plural(result.checked, 'formula') }} in the whole workbook.</p>
              <p v-if="result.skipped">{{ plural(result.skipped, 'long or unsupported formula') }} could not be checked.</p>
              <p v-if="result.limited.length">
                Only the first 5,000,000 formulas of a sheet are checked. {{ names(result.limited) }} has more.
              </p>
              <p v-if="result.unread.length">Could not be read: {{ names(result.unread) }}.</p>
              <p v-if="result.count">
                {{ plural(result.count, 'match', 'matches')
                }}{{ result.count > result.shown ? `. The first ${result.shown} are listed` : '' }}.
              </p>
              <p v-else>No matches in the formulas checked.</p>
            </div>
            <section v-for="s in result.sheets" :key="s.name" class="stack">
              <strong
                >{{ shownAs(s.name) }}{{ tabOf(s.name)?.hidden ? ' · Hidden' : '' }} · {{ s.count.toLocaleString() }}</strong
              >
              <button v-for="hit in s.hits" :key="hit" class="btn" @click="emit('visit', sheetTarget(shownAs(s.name), hit))">
                Go to {{ shownAs(s.name) === sheet ? '' : shownAs(s.name) + ' · ' }}{{ hit }}
              </button>
            </section>
          </template>
        </template>
      </template>
    </div>
  </SidePanel>
</template>

<style scoped>
.btn,
code {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
</style>
