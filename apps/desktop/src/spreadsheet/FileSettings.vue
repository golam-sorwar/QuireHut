<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { dateForms, sample, type Numbers } from './numbers';
/** How this file is calculated, which it keeps itself, and how numbers are typed and shown here. */
const props = defineProps<{
  numbers: Numbers;
  manual: boolean;
  /** Why the way of calculating stays as it is. */
  why: string;
  /** Whether the form of numbers is there again when the file is opened the next time. */
  lasting: boolean;
}>();
const emit = defineEmits<{ close: []; save: [numbers: Numbers, manual: boolean] }>();
const manual = ref(props.manual),
  decimal = ref(props.numbers.decimal),
  group = ref(props.numbers.group),
  dates = ref(props.numbers.dates);
const groups = [
  [',', 'Comma'],
  ['.', 'Point'],
  [' ', 'Space'],
  ["'", 'Apostrophe'],
  ['', 'None'],
] as const;
// The same sign can't mean both.
watch(decimal, (now) => {
  if (group.value === now) group.value = now === ',' ? '.' : ',';
});
const chosen = computed<Numbers>(() => ({ decimal: decimal.value, group: group.value, dates: dates.value }));
</script>
<template>
  <ModalDialog title="Settings of this file" @close="emit('close')">
    <form class="stack" @submit.prevent="emit('save', chosen, manual)">
      <fieldset class="stack">
        <legend>Calculate formulas</legend>
        <label class="row"><input type="radio" :value="false" v-model="manual" :disabled="!!why" /> Automatically</label>
        <label class="row"><input type="radio" :value="true" v-model="manual" :disabled="!!why" /> Only with Calculate now</label>
        <p class="hint">{{ why || 'The workbook keeps this, so Excel does the same. Saving always calculates.' }}</p>
      </fieldset>
      <fieldset class="stack">
        <legend>Numbers and dates</legend>
        <div class="signs">
          <label class="stack"
            >Decimal sign
            <select v-model="decimal" class="select">
              <option value=".">Point</option>
              <option value=",">Comma</option>
            </select>
          </label>
          <label class="stack"
            >Thousands sign
            <select v-model="group" class="select">
              <option v-for="[sign, name] in groups" :key="sign" :value="sign" :disabled="sign === decimal">{{ name }}</option>
            </select>
          </label>
          <label class="stack"
            >Dates
            <select v-model="dates" class="select">
              <option v-for="[form, example] in dateForms" :key="form" :value="form">{{ example }}</option>
            </select>
          </label>
        </div>
        <p>
          Example: <strong>{{ sample(chosen) }}</strong>
        </p>
        <p class="hint">
          For typing and reading in this table only. The file keeps its values, and formulas keep the decimal point.
          {{ lasting ? 'This computer remembers it for this file.' : 'It counts until the file is closed.' }}
        </p>
      </fieldset>
      <div class="row">
        <button class="btn" type="button" @click="emit('close')">Cancel</button>
        <button class="btn primary">Save settings</button>
      </div>
    </form>
  </ModalDialog>
</template>
<style scoped>
fieldset {
  margin: 0;
  padding: 0;
  border: 0;
}
legend {
  padding: 0 0 var(--gap-2);
  font-weight: 600;
}
.signs {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: var(--gap-3);
}
</style>
