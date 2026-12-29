<script setup lang="ts">
import { computed, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import SidePanel from '@/components/work/SidePanel.vue';
import { fills } from './fills';
import { contrast } from './highlight';
/** Colour rules that follow the values. Every choice is written into the workbook at once and can be undone. */
defineProps<{ address: string; busy: boolean; /** Whether the selected cells have a rule already. */ has: boolean }>();
const emit = defineEmits<{ close: []; rule: [step: Record<string, string | string[]>]; clear: [] }>();
const kinds = [
  ['greater', 'Greater than'],
  ['less', 'Less than'],
  ['between', 'Between'],
  ['equal', 'Equal to'],
  ['contains', 'Text contains'],
  ['duplicate', 'Values that repeat'],
  ['top', 'Largest values'],
  ['bottom', 'Smallest values'],
  ['above', 'Above the average'],
  ['below', 'Below the average'],
] as const;
const scales = [
  ['Red to green', ['#f28b82', '#fff2b3', '#81c995']],
  ['Green to red', ['#81c995', '#fff2b3', '#f28b82']],
  ['White to blue', ['#ffffff', '#6fa8ec']],
  ['White to orange', ['#ffffff', '#f3a64f']],
] as const;
const bars = [
  ['Blue', '#6fa8ec'],
  ['Green', '#74c08a'],
  ['Orange', '#f3a64f'],
  ['Violet', '#b08be0'],
] as const;
const stripes = [
  ['Grey', '#f0f1f3'],
  ['Blue', '#e6eefb'],
  ['Green', '#e5f4ea'],
  ['Amber', '#fdf3d8'],
] as const;
const kind = ref<(typeof kinds)[number][0]>('greater'),
  value = ref(''),
  other = ref(''),
  fill = ref<string>(fills[0][1]);
const numbers = computed(() => ['greater', 'less', 'between', 'equal'].includes(kind.value));
const count = computed(() => kind.value === 'top' || kind.value === 'bottom');
function change() {
  value.value = count.value ? '10' : '';
  other.value = '';
}
function add() {
  const step: Record<string, string> = { kind: kind.value, fill: fill.value };
  if (numbers.value || count.value || kind.value === 'contains') step.value = String(value.value);
  if (kind.value === 'between') step.other = String(other.value);
  emit('rule', step);
}
</script>
<template>
  <SidePanel size="sheet" title="Colour rules" @close="emit('close')">
    <fieldset :disabled="busy" class="stack">
      <legend>{{ address }}</legend>
      <p class="hint">The colours follow the values when they change.</p>
      <h3>Shades</h3>
      <div class="tiles">
        <button
          v-for="[name, colours] in scales"
          :key="name"
          type="button"
          class="btn tile"
          @click="emit('rule', { kind: 'scale', colours: [...colours] })"
        >
          <i :style="{ background: `linear-gradient(to right, ${colours.join(', ')})` }" />{{ name }}
        </button>
      </div>
      <h3>Bars</h3>
      <div class="tiles">
        <button
          v-for="[name, colour] in bars"
          :key="name"
          type="button"
          class="btn tile"
          :aria-label="name + ' bars'"
          @click="emit('rule', { kind: 'bars', fill: colour })"
        >
          <i :style="{ background: `linear-gradient(to right, ${colour} 65%, transparent 65%)` }" />{{ name }}
        </button>
      </div>
      <h3>Stripes</h3>
      <div class="tiles">
        <button
          v-for="[name, colour] in stripes"
          :key="name"
          type="button"
          class="btn tile"
          :aria-label="name + ' stripes on every second row'"
          @click="emit('rule', { kind: 'stripes', fill: colour })"
        >
          <i class="rows" :style="{ '--stripe': colour }" />{{ name }}
        </button>
      </div>
      <form class="stack" @submit.prevent="add">
        <h3>Colour cells that are…</h3>
        <select class="select" v-model="kind" aria-label="Condition" @change="change">
          <option v-for="[id, name] in kinds" :key="id" :value="id">{{ name }}</option>
        </select>
        <div v-if="numbers" class="row">
          <input
            class="input"
            type="number"
            step="any"
            required
            v-model="value"
            :aria-label="kind === 'between' ? 'From' : 'Value'"
          />
          <template v-if="kind === 'between'"
            >to<input class="input" type="number" step="any" required v-model="other" aria-label="To"
          /></template>
        </div>
        <label v-else-if="count" class="stack"
          >How many<input class="input" type="number" min="1" max="1000" required v-model="value" />
        </label>
        <label v-else-if="kind === 'contains'" class="stack"
          >Text<input class="input" maxlength="255" required v-model="value" />
        </label>
        <div class="row fills" role="radiogroup" aria-label="Colour">
          <label
            v-for="[name, colour] in fills"
            :key="name"
            :title="name"
            :style="{ background: colour, color: contrast(colour) }"
          >
            <input class="sr" type="radio" name="fill" :value="colour" v-model="fill" :aria-label="name" />
            <AppIcon v-if="fill === colour" name="check" :size="16" />
          </label>
          <input type="color" v-model="fill" aria-label="Own colour" title="Own colour" />
        </div>
        <button class="btn primary"><AppIcon name="fill-colour" :size="16" />Add rule</button>
      </form>
      <button class="btn" type="button" :disabled="!has" @click="emit('clear')">
        <AppIcon name="trash" :size="16" />Remove the rules of these cells
      </button>
    </fieldset>
  </SidePanel>
</template>
<style scoped>
fieldset {
  min-width: 0;
  border: 0;
  padding: 0;
}
legend {
  font-weight: 600;
  margin-bottom: 8px;
}
h3 {
  font-size: 13px;
  margin: 4px 0 0;
}
.tiles {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(110px, 1fr));
  gap: 8px;
}
.tile {
  flex-direction: column;
  align-items: stretch;
  gap: 8px;
  padding: 8px;
  height: auto;
  font-size: 13px;
}
.tile i {
  height: 14px;
  border: 1px solid var(--line);
  border-radius: 3px;
}
.tile .rows {
  height: 24px;
  background: repeating-linear-gradient(#ffffff 0 6px, var(--stripe) 6px 12px);
}
.fills label {
  position: relative;
  display: grid;
  place-items: center;
  width: 32px;
  height: 32px;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  cursor: pointer;
}
.fills label:focus-within {
  outline: 2px solid var(--accent, var(--action));
  outline-offset: 2px;
}
input[type='color'] {
  width: 40px;
  height: 32px;
  padding: 2px;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--panel);
}
</style>
