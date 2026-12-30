<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import SidePanel from '@/components/work/SidePanel.vue';
import { AppError, call } from '@/lib/bridge';
import { readFailure } from './read';
import { origins, rowNumbers, sheetTable, workbookNotices } from './save';
import type { SheetView } from './view';

const props = defineProps<{ view: SheetView }>();
const omitted = computed(() => workbookNotices(props.view.book.notices, props.view.sheet.notices).omitted);
const all = computed(() => rowNumbers(props.view));
const visible = computed(() => rowNumbers(props.view, true));
const scope = ref<'all' | 'visible'>('all');
const format = ref<'csv' | 'xlsx'>('xlsx');
const rows = computed(() => (scope.value === 'all' ? all.value : visible.value));
const busy = ref(false),
  message = ref(''),
  error = ref('');
watch([scope, format, () => props.view.panel, () => props.view.table, () => props.view.order], () => {
  error.value = '';
  message.value = '';
});
async function save() {
  if (!rows.value.length || busy.value) return;
  const view = props.view;
  const chosen = format.value;
  busy.value = true;
  message.value = '';
  error.value = '';
  try {
    const table = sheetTable(view, rows.value);
    const name = view.book.name.replace(/\.(xlsx|[ct]sv)$/i, '') + '-copy.' + chosen;
    const dest = await call('pickSave', { name });
    if (!dest) return;
    // The broker checks every origin against the destination, including aliases.
    await call('runTool', {
      kind: 'sheet.export',
      handles: origins(view),
      saveGrant: dest.grant,
      params: { format: chosen, table },
    });
    message.value = 'Saved ' + table.rows.length.toLocaleString() + (table.rows.length === 1 ? ' row.' : ' rows.');
  } catch (e) {
    error.value = e instanceof Error && !(e instanceof AppError) ? e.message : readFailure(e);
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <SidePanel v-if="view.panel === 'save'" title="Save a copy" @close="view.panel = null">
    <form class="stack" :aria-busy="busy" @submit.prevent="save">
      <label class="stack"
        >Format
        <select v-model="format" aria-label="Format" class="select" :disabled="busy">
          <option value="xlsx">Excel (.xlsx)</option>
          <option value="csv">CSV (.csv)</option>
        </select>
      </label>
      <fieldset class="stack" :disabled="busy">
        <legend>{{ view.sheet.name }}</legend>
        <label class="row"><input type="radio" v-model="scope" value="all" /> All rows ({{ all.length.toLocaleString() }})</label>
        <label class="row"
          ><input type="radio" v-model="scope" value="visible" /> Visible rows ({{ visible.length.toLocaleString() }})</label
        >
      </fieldset>
      <p class="hint">
        The copy starts with heading row {{ view.heading }}.
        {{ scope === 'visible' ? 'It keeps the current order.' : 'It leaves out view filters and sorting.' }}
      </p>
      <p v-if="view.sheet.hiddenRows.length || view.sheet.hiddenColumns.length" class="hint">
        Hidden workbook rows and columns are left out.
      </p>
      <p class="hint">The copy keeps displayed values. Colours and formulas are not kept.</p>
      <p v-if="omitted">{{ omitted }}</p>
      <button type="submit" class="btn primary" :disabled="busy || !rows.length || !view.columns.length">
        {{ busy ? 'Saving…' : 'Save a copy' }}
      </button>
      <p v-if="!rows.length" class="hint">There are no rows to save.</p>
      <p v-if="error" role="alert">{{ error }}</p>
      <p v-if="message" role="status">{{ message }}</p>
    </form>
  </SidePanel>
</template>
<style scoped>
fieldset {
  min-width: 0;
  padding: 12px;
  border: 1px solid var(--line);
  border-radius: var(--r);
}
legend {
  padding: 0 4px;
  font-weight: 600;
  max-width: 100%;
}
[role='alert'] {
  color: var(--danger);
}
</style>
