<script setup lang="ts">
import { ref } from 'vue';
import SidePanel from '@/components/work/SidePanel.vue';
import type { SheetView } from './view';
import { defaultImportOptions, type DataImportOptions } from '@/lib/data';
const props = defineProps<{ view: SheetView; notices: string[] }>();
const emit = defineEmits<{ read: [options: DataImportOptions] }>();
const sheet = props.view.sheet;
const delimited = !!sheet.delimiter && !!props.view.file;
const heading = ref(props.view.heading);
const delimiter = ref(sheet.delimiter);
const encoding = ref(sheet.encoding.toLowerCase());
const dates = ref(sheet.dateConvention);
function apply() {
  const view = props.view;
  if (view.table) return;
  if (
    delimited &&
    (delimiter.value !== sheet.delimiter ||
      encoding.value !== sheet.encoding.toLowerCase() ||
      dates.value !== sheet.dateConvention)
  ) {
    emit('read', {
      ...defaultImportOptions(),
      delimiter: delimiter.value,
      encoding: encoding.value,
      dateConvention: dates.value,
      headerRow: heading.value - 1,
    });
    return;
  }
  view.heading = heading.value;
  view.confirmed = true;
  view.panel = null;
}
</script>
<template>
  <SidePanel title="How was this read?" @close="view.panel = null">
    <form class="stack" @submit.prevent="apply">
      <p v-for="line in notices" :key="line" class="hint">{{ line }}</p>
      <p v-if="view.table" class="hint">
        Heading row {{ view.heading }} is fixed for this table.
        <span v-if="view.file && view.sheet.rows.length">Undo the cleaning steps to change how the file is read.</span>
      </p>
      <label v-else class="stack"
        >Heading row<input
          aria-label="Heading row"
          class="input"
          type="number"
          v-model.number="heading"
          required
          min="1"
          :max="view.allRows.at(-1)"
      /></label>
      <template v-if="delimited && !view.table">
        <label class="stack"
          >Separator
          <select v-model="delimiter" class="select" aria-label="Separator">
            <option value=",">Comma</option>
            <option value=";">Semicolon</option>
            <option :value="'\t'">Tab</option>
            <option value="|">Vertical bar</option>
          </select>
        </label>
        <label class="stack"
          >Encoding
          <select v-model="encoding" class="select" aria-label="Encoding">
            <option value="utf-8">UTF-8</option>
            <option value="utf-8-bom">UTF-8 with a byte order mark</option>
            <option value="utf-16le">UTF-16 LE</option>
            <option value="utf-16be">UTF-16 BE</option>
            <option value="windows-1252">Windows-1252</option>
            <option value="iso-8859-1">ISO-8859-1</option>
          </select>
        </label>
        <label class="stack"
          >Date order
          <select v-model="dates" class="select" aria-label="Date order">
            <option value="auto">Automatic</option>
            <option value="ymd">Year, month, day</option>
            <option value="mdy">Month, day, year</option>
            <option value="dmy">Day, month, year</option>
          </select>
        </label>
      </template>
      <template v-else>
        <p>Separator · {{ sheet.delimiter === '\t' ? 'Tab' : (sheet.delimiter ?? 'Workbook cells') }}</p>
        <p>Encoding · {{ sheet.encoding }}</p>
        <p>
          Date order ·
          {{ ['1900', '1904'].includes(sheet.dateConvention) ? 'Excel ' + sheet.dateConvention : sheet.dateConvention }}
        </p>
      </template>
      <button v-if="!view.table" type="submit" class="btn">{{ delimited ? 'Read again' : 'Use heading row' }}</button>
    </form>
  </SidePanel>
</template>
