<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, useTemplateRef, watch } from 'vue';
import SidePanel from '@/components/work/SidePanel.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import AppIcon from '@/components/AppIcon.vue';
import { useShortcuts, useVisible, label, mac, modals, combo } from '@/lib/shortcuts';
import type { SheetView } from './view';
import { findCells } from './find';
import { iconOf } from './commands';
import type { WorkAction } from '@/components/work/action';
import { scope, printSelection } from './find/selection';

const props = defineProps<{ view: SheetView }>();
const field = useTemplateRef<HTMLInputElement>('field');
const query = ref('');
const matches = shallowRef<number[]>([]);
const index = ref(0);
const searching = ref(false);
const dialog = ref<'Copy' | 'Print'>();
const failed = ref('');
const selection = computed(() => scope(props.view));
const visible = useVisible();
const open = computed(() => props.view.panel === 'find');
const large = computed(() => dialog.value === 'Print' && selection.value.rows * selection.value.columns > 50000);
function focus() {
  field.value?.focus();
  field.value?.select();
}
function find() {
  if (!props.view.compare) {
    props.view.panel = 'find';
    nextTick(focus);
  }
}
function go(by: number) {
  const n = matches.value.length;
  if (!n) return;
  index.value = (index.value + n + by) % n;
  const offset = matches.value[index.value]!;
  const width = props.view.columns.length;
  props.view.grid?.select(Math.floor(offset / width) + 1, (offset % width) + 1);
}
watch(open, (on) => {
  if (on) nextTick(focus);
});
watch([query, open, () => props.view.rows, () => props.view.columns], (_, __, clean) => {
  matches.value = [];
  index.value = 0;
  searching.value = false;
  if (!query.value || !open.value) return;
  searching.value = true;
  const timer = setTimeout(() => {
    matches.value = findCells(props.view, query.value);
    searching.value = false;
    go(0);
  }, 100);
  clean(() => clearTimeout(timer));
});
function ask(action: 'Copy' | 'Print') {
  if (props.view.compare || !props.view.grid) return;
  failed.value = '';
  dialog.value = action;
}
async function confirm() {
  if (large.value) return;
  if (dialog.value === 'Print') {
    try {
      await printSelection(props.view);
    } catch {
      failed.value = 'Printing could not start. Close other print windows and try again.';
      return;
    }
  } else if (!(await props.view.grid?.copy())) {
    failed.value = 'Could not copy the selection. Check clipboard access or select fewer cells.';
    return;
  }
  dialog.value = undefined;
}
watch(
  () => props.view,
  (view, _, clean) => {
    const menu: WorkAction[] = [
      {
        label: 'Filter this column',
        icon: iconOf('filter'),
        run: () => {
          view.panel = 'filter';
        },
      },
      { label: 'Print selection', icon: iconOf('print'), keys: label(combo('print')), run: () => ask('Print') },
    ];
    view.menu = [...menu, ...view.menu];
    const copy = () => ask('Copy');
    view.copy = copy;
    clean(() => {
      view.menu = view.menu.filter((item) => !menu.includes(item));
      if (view.copy === copy) view.copy = null;
    });
  },
  { immediate: true },
);
useShortcuts({ find, print: () => ask('Print') });
// Keep the Control shortcuts usable alongside Command on a Mac.
function control(e: KeyboardEvent) {
  if (
    !mac ||
    !e.ctrlKey ||
    e.altKey ||
    e.metaKey ||
    e.shiftKey ||
    e.defaultPrevented ||
    !visible.value ||
    props.view.compare ||
    modals.open
  )
    return;
  const key = e.key.toLowerCase();
  if (key === 'f' && combo('find') === 'Mod+F') find();
  else if (key === 'p' && combo('print') === 'Mod+P') ask('Print');
  else return;
  e.preventDefault();
}
onMounted(() => window.addEventListener('keydown', control));
onBeforeUnmount(() => window.removeEventListener('keydown', control));
</script>
<template>
  <SidePanel v-if="open" title="Find" @close="view.panel = null">
    <div class="stack">
      <label class="stack"
        >Find in visible cells<input
          ref="field"
          class="input"
          type="search"
          v-model="query"
          @keydown.enter.prevent="go($event.shiftKey ? -1 : 1)"
      /></label>
      <p class="hint" role="status">
        {{
          searching
            ? 'Searching…'
            : matches.length
              ? (index + 1).toLocaleString() + ' of ' + matches.length.toLocaleString()
              : query
                ? 'No matches. Try another word.'
                : 'Enter a word or number.'
        }}
      </p>
      <div class="row wrap">
        <button type="button" class="btn" :disabled="!matches.length" @click="go(-1)">
          <AppIcon name="up" :size="16" />Previous
        </button>
        <button type="button" class="btn" :disabled="!matches.length" @click="go(1)">
          <AppIcon name="down" :size="16" />Next
        </button>
      </div>
    </div>
  </SidePanel>
  <ModalDialog v-if="dialog" :title="dialog + ' selection'" @close="dialog = undefined">
    <div class="stack">
      <strong>{{ view.sheet.name }} · {{ selection.label }}</strong>
      <p>
        {{ selection.rows.toLocaleString() }} visible {{ selection.rows === 1 ? 'row' : 'rows' }} ·
        {{ selection.columns.toLocaleString() }} {{ selection.columns === 1 ? 'column' : 'columns' }}.
      </p>
      <p class="hint">Only displayed values in the current order. Hidden and filtered cells are excluded.</p>
      <p v-if="large" role="alert">Select up to 50,000 cells to print at a time.</p>
      <p v-if="failed" role="alert">{{ failed }}</p>
      <div class="row end">
        <button class="btn" type="button" @click="dialog = undefined">Cancel</button>
        <button class="btn primary" type="button" autofocus :disabled="large" @click="confirm">{{ dialog }}</button>
      </div>
    </div>
  </ModalDialog>
</template>
<style scoped>
.end {
  justify-content: flex-end;
}
</style>
<style>
@media print {
  .print-selection {
    color: #000;
    background: #fff;
    font-size: 12px;
    padding: 12mm;
  }
  .print-selection table {
    width: 100%;
    table-layout: fixed;
    border-collapse: collapse;
    break-after: page;
  }
  .print-selection table:last-child {
    break-after: auto;
  }
  .print-selection caption {
    font-weight: 600;
    text-align: left;
    padding-bottom: 8px;
    overflow-wrap: anywhere;
  }
  .print-selection tr {
    break-inside: avoid;
  }
  .print-selection td {
    border: 1px solid #999;
    padding: 4px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
}
</style>
