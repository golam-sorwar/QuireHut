<script setup lang="ts">
import { computed, ref } from 'vue';
import type { GridRange } from '@/components/grid/grid';
import SidePanel from '@/components/work/SidePanel.vue';
import type { windowEditor } from './windowEditor';
const props = defineProps<{
  editor: ReturnType<typeof windowEditor>;
  address: string;
  selection: GridRange;
  source: number;
  column: number;
  sourceLast: number;
  columnLast: number;
  locked: boolean;
  filtered: boolean;
  sheet: string;
  streaming?: boolean;
  /** The change to start with. */
  initial?: string;
}>();
const emit = defineEmits<{ close: [] }>();
const actions = {
  choiceList: 'Dropdown list',
  colourRule: 'Colour rule',
  freeze: 'Freeze rows and columns',
  unfreeze: 'Unfreeze panes',
  merge: 'Merge selected cells',
  unmerge: 'Unmerge selected cells',
  insertRow: 'Insert row',
  insertColumn: 'Insert column',
  hideRow: 'Hide row',
  unhideRow: 'Unhide rows',
  hideColumn: 'Hide column',
  unhideColumn: 'Unhide columns',
  moveRow: 'Move row',
  moveColumn: 'Move column',
  deleteRow: 'Delete row',
  deleteColumn: 'Delete column',
  addSheet: 'Add sheet',
  renameSheet: 'Rename sheet',
  copySheet: 'Copy sheet',
  moveSheet: 'Move sheet',
  deleteSheet: 'Delete sheet',
  hideSheet: 'Hide sheet',
  showSheet: 'Show hidden sheet',
};
type Op = keyof typeof actions;
/** Changes that are made elsewhere and only listed here. */
const others: Record<string, string> = { fold: 'Fold or show a group', link: 'Link', note: 'Comment', chart: 'Chart' };
const streamingBlocked = new Set<Op>([
  'insertColumn',
  'deleteColumn',
  'moveRow',
  'moveColumn',
  'hideColumn',
  'unhideColumn',
  'addSheet',
  'renameSheet',
  'copySheet',
  'moveSheet',
  'deleteSheet',
  'hideSheet',
  'showSheet',
]);
const action = ref<Op>(props.initial && props.initial in actions ? (props.initial as Op) : 'freeze'),
  name = ref(''),
  position = ref(1);
const list = ref(''),
  kind = ref('greater'),
  threshold = ref(''),
  fill = ref('#f3bc61');
const rows = ref(Math.max(0, props.selection.firstRow - 1)),
  columns = ref(Math.max(0, props.selection.firstColumn - 1));
const steps = computed(() => props.editor.state.value?.steps ?? []);
const unavailableReason = computed(() =>
  props.streaming && streamingBlocked.has(action.value)
    ? 'This change is not available when streaming a very large Excel workbook. Save a smaller copy first.'
    : '',
);
/** These change every selected cell and need both ends. The last row is 0 until it is known. */
const whole = ['merge', 'unmerge', 'choiceList', 'colourRule'];
const canApply = computed(
  () =>
    !props.filtered &&
    !props.locked &&
    !unavailableReason.value &&
    !!props.source &&
    !!props.column &&
    (!whole.includes(action.value) || (!!props.sourceLast && !!props.columnLast)),
);
function add() {
  if (unavailableReason.value) return;
  const op = action.value;
  const step: Record<string, unknown> = { op };
  if (op === 'freeze') Object.assign(step, { rows: rows.value, columns: columns.value });
  else if (op === 'unfreeze' || op === 'unhideRow' || op === 'unhideColumn') {
    // Applies to the whole sheet / clears hidden flags.
  } else if (whole.includes(op)) {
    Object.assign(step, {
      firstRow: props.source,
      lastRow: props.sourceLast,
      firstColumn: props.column,
      lastColumn: props.columnLast,
    });
    if (op === 'choiceList')
      step.values = list.value
        .split(/\r?\n/)
        .map((s) => s.trim())
        .filter(Boolean);
    if (op === 'colourRule') Object.assign(step, { kind: kind.value, value: threshold.value, fill: fill.value });
  } else if (['addSheet', 'copySheet', 'renameSheet', 'showSheet'].includes(op)) step.name = name.value.trim();
  else if (op === 'hideSheet') {
    if (name.value.trim()) step.name = name.value.trim();
  } else if (op === 'moveSheet') step.at = position.value;
  else if (op !== 'deleteSheet') {
    step.at = op.endsWith('Column') ? props.column : props.source;
    if (op.startsWith('move')) step.to = position.value;
  }
  void props.editor.run(() => props.editor.update('change', { operation: 'layout', step }));
}
</script>
<template>
  <SidePanel title="Workbook layout" @close="emit('close')">
    <form @submit.prevent="add" class="stack">
      <strong class="clip">{{ sheet }} · {{ address }}</strong>
      <label
        >Change<select aria-label="Layout action" class="input" v-model="action">
          <option v-for="(label, id) in actions" :key="id" :value="id">
            {{ label }}{{ streaming && streamingBlocked.has(id as Op) ? ' (smaller files only)' : '' }}
          </option>
        </select></label
      >
      <p v-if="unavailableReason" role="status">{{ unavailableReason }}</p>
      <template v-if="action === 'freeze'">
        <label>Rows from the top<input type="number" class="input" min="0" max="1048575" required v-model.number="rows" /></label>
        <label
          >Columns from the left<input type="number" class="input" min="0" max="16383" required v-model.number="columns"
        /></label>
      </template>
      <template v-else-if="action === 'choiceList'">
        <label
          >List items<textarea class="input" required aria-label="List items" maxlength="255" rows="4" v-model="list" />
        </label>
        <p class="hint">One item per line. Leave out commas and quotation marks.</p>
      </template>
      <template v-else-if="action === 'colourRule'">
        <label
          >Condition<select v-model="kind" class="input">
            <option value="greater">Greater than</option>
            <option value="less">Less than</option>
            <option value="contains">Text contains</option>
          </select></label
        >
        <label
          >Compare value<input aria-label="Compare value" class="input" required v-model="threshold" maxlength="255"
        /></label>
        <label class="row"><input type="color" v-model="fill" /> Fill colour</label>
        <p class="hint">The colour follows each value as you edit.</p>
      </template>
      <label v-else-if="['addSheet', 'copySheet', 'renameSheet', 'showSheet'].includes(action)"
        >Sheet name<input class="input" maxlength="31" v-model="name" required
      /></label>
      <label v-else-if="action === 'hideSheet'"
        >Sheet name (optional)<input class="input" maxlength="31" v-model="name" :placeholder="sheet"
      /></label>
      <label v-else-if="action.startsWith('move')"
        >Destination position<input class="input" type="number" min="1" max="1048576" required v-model.number="position"
      /></label>
      <p v-if="action.startsWith('delete')" role="alert">
        This removes the selected {{ action.slice(6).toLowerCase() }} and its contents from the saved copy.
      </p>
      <p v-if="filtered" role="status">Clear filters and restore the original order to edit the layout.</p>
      <p class="hint">Changes appear immediately in the grid, support Undo and Redo, and are written when you save a copy.</p>
      <button class="btn primary" :disabled="!canApply">Apply to workbook</button>
      <template v-if="steps.length"
        ><strong>Workbook changes</strong>
        <ol>
          <li v-for="(step, i) in steps" :key="i">
            {{ actions[step.op as Op] ?? others[step.op] ?? step.op }} {{ step.name ?? step.at ?? ''
            }}{{ step.to ? ' → ' + step.to : '' }}
          </li>
        </ol>
        <button type="button" class="btn" :disabled="locked || !editor.state.value?.canUndo" @click="editor.undo()">
          Undo latest change
        </button></template
      >
    </form>
  </SidePanel>
</template>
