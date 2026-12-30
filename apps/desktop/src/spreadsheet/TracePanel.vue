<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { SheetCell } from '@/bindings/SheetCell';
import SidePanel from '@/components/work/SidePanel.vue';
import { plural } from '@/lib/format';
import { useVisible } from '@/lib/shortcuts';
import { numericValue, type ReadCells } from './audit';
import { area } from './figure';
import { explained, helpFor } from './functions';
import { reason } from './read';
import { dependents, type DependentPage, type precedents, type Scan, sheetTarget, steps, traceInputs } from './trace';

const props = defineProps<{
  address: string;
  cell?: SheetCell;
  sheet: string;
  trace: ReturnType<typeof precedents>;
  scope: { sourceColumns: number[] };
  read: ReadCells;
  scan?: Scan;
  position: (source: number) => Promise<number | null | undefined>;
  busy: boolean;
  waiting?: number;
}>();
const emit = defineEmits<{ close: []; visit: [target: string] }>();
const formula = computed(() => (props.cell?.formula ? '=' + props.cell.formula.replace(/^=/, '') : ''));
const help = computed(() => helpFor(/^=[a-z.]+\(/i.exec(formula.value)?.[0] ?? ''));
const start = computed(() => props.address.split(':')[0]!);
const visible = useVisible();
const result = shallowRef<DependentPage>(),
  scanning = ref(false),
  checked = ref(0),
  message = ref('');
let run = 0;
function reset() {
  run++;
  scanning.value = false;
  checked.value = 0;
  result.value = undefined;
  message.value = '';
}
watch([visible, () => props.address, () => props.sheet, () => props.cell, () => props.scope, () => props.busy], reset);
onBeforeUnmount(reset);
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
    const found = await dependents(start.value, props.scan, (n) => {
      if (id !== run) return false;
      checked.value = n;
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
  async ([info, cell, scope, busy, waiting], _, cleanup) => {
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
    const expected = numericValue(cell.kind, cell.raw);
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
      const values = await traceInputs(info.inputs, scope.sourceColumns, props.position, props.read, () => current);
      if (current && values) lines.value = steps(info, values, expected);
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
            <button v-if="input.target" class="btn" @click="emit('visit', input.target)">{{ input.text }}</button>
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
        <p>Direct references in visible cells on this sheet only. Names and calculated addresses are not followed.</p>
        <p v-if="address.includes(':') || !area(address)">Select one cell to find formulas that use it.</p>
        <template v-else>
          <button class="btn" @click="findUses">{{ scanning ? 'Stop checking' : `Find formulas that use ${start}` }}</button>
          <p v-if="scanning" role="status">Checking… {{ plural(checked, 'cell') }}</p>
          <p v-else-if="message" role="status">{{ message }}</p>
          <template v-else-if="result">
            <div role="status">
              <strong v-if="result.limited || result.skipped">Partial results.</strong>
              <p>Checked {{ result.checked.toLocaleString() }} of {{ plural(result.total, 'cell') }}.</p>
              <p v-if="result.skipped">Skipped {{ plural(result.skipped, 'long or unsupported formula') }}.</p>
              <p v-if="result.limited">The search reached its limit. At most 100 matches are shown.</p>
              <p v-if="result.hits.length">Showing {{ plural(result.hits.length, 'match', 'matches') }}.</p>
              <p v-else>No matches in the formulas checked.</p>
            </div>
            <button v-for="hit in result.hits" :key="hit" class="btn" @click="emit('visit', sheetTarget(sheet, hit))">
              Go to {{ hit }}
            </button>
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
