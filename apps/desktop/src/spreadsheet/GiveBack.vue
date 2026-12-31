<script setup lang="ts">
import { ref } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { GridRange } from '@/components/grid/grid';
import ModalDialog from '@/components/ModalDialog.vue';
import AppIcon from '@/components/AppIcon.vue';
import { call } from '@/lib/bridge';
import { notify } from '@/lib/store';
import { readFailure } from './read';
const props = defineProps<{
  file: OpenedFile;
  selection: GridRange;
  omitted: string;
  disabled: boolean;
  ask: (name: string, params: Record<string, unknown>, grant: string) => Promise<{ copy?: OpenedFile } | undefined>;
}>();
const opened = ref(false),
  format = ref('xlsx'),
  scope = ref('visible'),
  busy = ref(false),
  error = ref(''),
  breakEvery = ref(0),
  repeatHeading = ref(true);
const formats = {
  xlsx: 'Excel workbook',
  csv: 'CSV',
  json: 'JSON rows',
  md: 'Markdown',
  html: 'HTML',
  sql: 'SQL',
  pdf: 'PDF for printing',
};
function start() {
  opened.value = true;
  error.value = '';
}
const emit = defineEmits<{ copied: [file: OpenedFile] }>();
defineExpose({ start });
async function write() {
  if (busy.value || props.disabled) return;
  busy.value = true;
  error.value = '';
  try {
    const name = props.file.name.replace(/\.[^.]+$/, '') + '-' + scope.value + '.' + format.value;
    const pick = await call('pickSave', { name });
    if (!pick) return;
    const result = await props.ask(
      'export',
      {
        scope: scope.value,
        selection: { ...props.selection },
        format: format.value,
        breakEvery: format.value === 'pdf' ? breakEvery.value : 0,
        repeatHeading: repeatHeading.value,
      },
      pick.grant,
    );
    if (result) {
      opened.value = false;
      // Only a spreadsheet can be read back and compared.
      if (result.copy && ['xlsx', 'csv'].includes(format.value)) {
        emit('copied', result.copy);
        notify(
          'Export complete',
          'Your original file is unchanged. To compare the copy with it, choose File → Check the saved copy.',
        );
      } else notify('Export complete', 'Your original file is unchanged.');
    }
  } catch (e) {
    error.value = readFailure(e);
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <button class="btn quiet" title="Export" aria-label="Export" type="button" :disabled="disabled" @click="start">
    <AppIcon name="extract" :size="16" /><span class="export-caption">Export</span>
  </button>
  <!-- The button can be folded away in a small window. Its dialog must not go with it. -->
  <Teleport to="body">
    <ModalDialog v-if="opened" title="Export spreadsheet" @close="!busy && (opened = false)">
      <form class="stack" @submit.prevent="write">
        <label
          >Rows<select class="input" v-model="scope">
            <option value="all">All rows and columns, including hidden ones</option>
            <option value="visible">Visible rows and columns</option>
            <option value="selection">Selected cells</option>
          </select></label
        >
        <label
          >Format<select class="input" v-model="format">
            <option v-for="(label, key) in formats" :key="key" :value="key">{{ label }}</option>
          </select></label
        >
        <template v-if="format === 'pdf'"
          ><label
            >Page break every (0 for automatic)<input
              class="input"
              v-model.number="breakEvery"
              type="number"
              min="0"
              max="1048576"
              required
            />
            rows</label
          >
          <label><input type="checkbox" v-model="repeatHeading" />Repeat heading on each page</label></template
        >
        <p class="muted">Exports the displayed values on this sheet, without formulas or workbook formatting.</p>
        <p v-if="omitted">{{ omitted }}</p>
        <p v-if="format === 'pdf'" class="muted">
          For pages with formatting and charts, choose File → Print and save them as a PDF there.
        </p>
        <p role="alert" v-if="error">{{ error }}</p>
        <div class="row">
          <button class="btn" type="button" :disabled="busy" @click="opened = false">Cancel</button
          ><button class="btn primary" type="submit" :disabled="busy">{{ busy ? 'Exporting…' : 'Save export' }}</button>
        </div>
      </form></ModalDialog
    >
  </Teleport>
</template>
<style scoped>
label {
  display: flex;
  align-items: center;
  gap: 12px;
  justify-content: space-between;
}
select {
  max-width: 80%;
}
</style>
