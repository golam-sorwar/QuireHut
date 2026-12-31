<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import type WorkGrid from '@/components/grid/WorkGrid.vue';
import type { GridRange } from '@/components/grid/grid';
import { plural } from '@/lib/format';
import { label } from '@/lib/shortcuts';
import { gridCell, nameOf, shortcutOf, type GridTool, type Handlers } from './commands';
import { readFailure } from './read';

const props = defineProps<{
  tool: GridTool;
  commands: Handlers;
  grid?: InstanceType<typeof WorkGrid>;
  selection: GridRange;
  address: string;
  labels: string[];
  position: (source: number) => number | Promise<number | null | undefined>;
  /** Shows the empty rows and columns after the data as far as this cell. */
  reach?: (row: number, column: number) => Promise<void>;
}>();
const emit = defineEmits<{ close: [] }>();
const destination = ref(''),
  problem = ref(''),
  looking = ref(false);
let closed = false;
onBeforeUnmount(() => (closed = true));
function close() {
  closed = true;
  emit('close');
  void nextTick(() => props.grid?.focus());
}
async function go() {
  if (looking.value || props.commands.goTo?.disabled) return;
  const parts = destination.value.split(':');
  const start = gridCell(parts[0]!, props.labels);
  const end = parts.length === 1 ? start : gridCell(parts[1]!, props.labels);
  if (!start || !end || parts.length > 2) {
    problem.value = 'Enter a cell or range, such as B2 or B2:D8.';
    return;
  }
  const grid = props.grid;
  looking.value = true;
  try {
    const from = await props.position(start.source);
    if (closed || grid !== props.grid || props.commands.goTo?.disabled) return;
    const to = start.source === end.source ? from : await props.position(end.source);
    if (closed || grid !== props.grid || props.commands.goTo?.disabled) return;
    if (!grid || !from || !to || !start.column || !end.column) {
      problem.value = 'That cell is hidden or outside this sheet. Check the address and filters.';
      return;
    }
    await props.reach?.(Math.max(from, to), Math.max(start.column, end.column));
    if (closed || grid !== props.grid) return;
    grid.select(from, start.column);
    if (from !== to || start.column !== end.column) grid.select(to, end.column, true);
    close();
  } catch (e) {
    problem.value = readFailure(e);
  } finally {
    looking.value = false;
  }
}

const actions = ['fill', 'series', 'clear'] as const;
const action = ref<(typeof actions)[number]>('fill');
const rows = computed(() => props.selection.lastRow - props.selection.firstRow + 1);
const width = computed(() => props.selection.lastColumn - props.selection.firstColumn + 1);
const targets = computed(() => width.value * (action.value === 'clear' ? rows.value : rows.value - 1));
function apply() {
  const command = props.commands[action.value];
  if (!command || command.disabled || !targets.value || props.commands.bulk?.disabled) return;
  close();
  command.run();
}
const shortcuts = ['goTo', 'find', 'edit', 'fill', 'clear', 'undo', 'redo', 'link', 'comment', 'calculate'] as const;
const movement = [
  ['Move one cell', 'Arrow keys'],
  ['Extend selection', 'Shift+Arrow'],
  ['Jump between filled blocks', 'Mod+Arrow'],
  ['Select row', 'Shift+Space'],
  ['Select column', 'Mod+Space'],
  ['Select all', 'Mod+A'],
  ['Copy selection', 'Mod+C'],
  ['Open cell menu', 'Shift+F10'],
] as const;
</script>
<template>
  <ModalDialog :title="nameOf(tool).replace('…', '')" @close="close">
    <form v-if="tool === 'goTo'" class="stack" @submit.prevent="go">
      <label class="stack"
        >Cell or range on this sheet
        <input
          v-model="destination"
          class="input"
          placeholder="B2 or B2:D8"
          maxlength="32"
          autofocus
          required
          :readonly="looking"
          @input="problem = ''"
        />
      </label>
      <p class="hint">
        Use the row numbers and column letters on the sheet. A range selects the visible cells between its ends in the current
        order.
      </p>
      <p v-if="problem" role="alert">{{ problem }}</p>
      <div class="row">
        <button type="button" class="btn" @click="close">Cancel</button>
        <button class="btn primary" :disabled="looking || !destination.trim() || commands.goTo?.disabled">Go to</button>
      </div>
    </form>
    <form v-else-if="tool === 'bulk'" class="stack" @submit.prevent="apply">
      <p>
        <strong>{{ address }}</strong> · {{ plural(rows * width, 'visible cell') }} in the current order
      </p>
      <label class="stack"
        >Action
        <select v-model="action" class="input" autofocus>
          <option v-for="id in actions" :key="id" :value="id">{{ nameOf(id) }}</option>
        </select>
      </label>
      <p role="status">
        <template v-if="!targets">Select a starting row and at least one row below it.</template>
        <template v-else-if="action === 'clear'">Remove values and formulas from {{ plural(targets, 'cell') }}.</template>
        <template v-else>
          {{ action === 'series' ? 'Continue whole numbers, dates or weekdays' : 'Copy values or formulas' }} from the first
          selected row, replacing {{ plural(targets, 'cell') }} below it.
        </template>
      </p>
      <div class="row">
        <button type="button" class="btn" @click="close">Cancel</button>
        <button class="btn primary" :disabled="!targets || commands.bulk?.disabled || commands[action]?.disabled">
          {{ nameOf(action) }}
        </button>
      </div>
    </form>
    <template v-else>
      <p class="hint">With the grid in focus</p>
      <dl tabindex="0" aria-label="Grid shortcuts">
        <template v-for="[name, key] in movement" :key="name">
          <dt>{{ name }}</dt>
          <dd>
            <kbd>{{ label(key) }}</kbd>
          </dd>
        </template>
        <template v-for="id in shortcuts" :key="id">
          <template v-if="commands[id]"
            ><dt>{{ nameOf(id) }}</dt>
            <dd>
              <kbd>{{ shortcutOf(id) }}</kbd>
            </dd></template
          >
        </template>
      </dl>
      <button class="btn" @click="close">Close</button>
    </template>
  </ModalDialog>
</template>
<style scoped>
dl {
  display: grid;
  grid-template-columns: 1fr auto;
  gap: var(--gap-1) var(--gap-4);
  overflow: auto;
  max-height: 62vh;
  line-height: 1.3;
  font-size: var(--text-m);
}
dd {
  margin: 0;
  text-align: right;
}
</style>
