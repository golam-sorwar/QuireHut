<script setup lang="ts">
import { computed, ref, useId, watch } from 'vue';
import SidePanel from '@/components/work/SidePanel.vue';
import type { SheetView } from './view';
import { chooseRange, comparisonTable } from './range';

const props = defineProps<{ view: SheetView }>();
const whole = ref(false);
const group = useId();
const open = computed(() => props.view.panel === 'range');
const selected = computed(() => chooseRange(props.view, false));
const range = computed(() => (whole.value ? chooseRange(props.view, true) : selected.value));
const message = computed(() => {
  const { rows, columns } = range.value;
  if (!rows.length || !columns.length) return 'Choose a heading followed by at least one visible row.';
  if (rows.length * columns.length > 5_000_000) return 'Select a smaller range or filter the rows before comparing.';
  return '';
});
watch([open, () => props.view.selection], () => {
  if (open.value) whole.value = !selected.value.rows.length;
});
function compare() {
  if (message.value) return;
  props.view.compare = comparisonTable(props.view, range.value);
  props.view.panel = null;
}
</script>
<template>
  <SidePanel v-if="open" title="Compare" @close="view.panel = null">
    <form class="stack" @submit.prevent="compare">
      <h3>{{ view.book.name }} · {{ view.sheet.name }}</h3>
      <label class="row"
        ><input type="radio" :name="group" :value="false" v-model="whole" :disabled="!selected.rows.length" /> Selected cells ·
        {{ selected.label }}</label
      >
      <label class="row"><input type="radio" :name="group" :value="true" v-model="whole" /> All visible cells</label>
      <p role="status">
        {{ range.rows.length.toLocaleString() }} {{ range.rows.length === 1 ? 'row' : 'rows' }} ·
        {{ range.columns.length.toLocaleString() }} {{ range.columns.length === 1 ? 'column' : 'columns' }}
      </p>
      <p class="hint">
        Row {{ view.heading }} supplies the headings. Only visible values below it are compared, in their current order.
      </p>
      <p v-if="message" role="alert">{{ message }}</p>
      <p v-else>Next, choose another file and sheet or paste cells.</p>
      <button class="btn" type="submit" :disabled="!!message">Use these cells</button>
    </form>
  </SidePanel>
</template>
