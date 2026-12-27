<script setup lang="ts">
import { computed } from 'vue';
import { references, suggestions } from './functions';
const props = defineProps<{ value: string }>();
const emit = defineEmits<{ choose: [value: string] }>();
const choices = computed(() => suggestions(props.value));
const parts = computed(() => references(props.value));
const coloured = computed(() => parts.value.some((t) => t.colour !== undefined));
</script>
<template>
  <div v-if="choices.length || coloured" class="formula-hints scroll">
    <code v-if="coloured" aria-hidden="true"
      ><span v-for="(token, i) in parts" :key="i" :data-colour="token.colour">{{ token.text }}</span></code
    >
    <div v-if="choices.length" role="group" aria-label="Formula suggestions">
      <button
        v-for="choice in choices"
        :key="choice"
        type="button"
        class="btn quiet"
        :aria-label="'Insert ' + choice"
        @mousedown.prevent
        @click="emit('choose', value.replace(/[a-z]+$/i, choice + '('))"
      >
        {{ choice }}
      </button>
    </div>
  </div>
</template>
<style scoped>
.formula-hints {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
  flex: none;
  white-space: nowrap;
  overflow-x: auto;
  background: var(--panel);
  padding: 3px 12px;
  border-bottom: 1px solid var(--line);
  font-size: 13px;
}
code {
  white-space: pre;
}
button {
  font: inherit;
  min-height: 28px;
  padding-block: 2px;
}
[data-colour] {
  font-weight: 650;
  text-decoration: underline;
  text-underline-offset: 2px;
}
[data-colour='0'] {
  color: #1556b9;
}
[data-colour='1'] {
  color: #8e3398;
}
[data-colour='2'] {
  color: #086641;
}
[data-colour='3'] {
  color: #a33626;
}
[data-colour='4'] {
  color: #915909;
}
[data-theme='dark'] [data-colour='0'] {
  color: #9fc1ff;
}
[data-theme='dark'] [data-colour='1'] {
  color: #efb4ff;
}
[data-theme='dark'] [data-colour='2'] {
  color: #8ee4c0;
}
[data-theme='dark'] [data-colour='3'] {
  color: #ffb7ab;
}
[data-theme='dark'] [data-colour='4'] {
  color: #ffd69c;
}
[data-theme='contrast'] [data-colour] {
  color: var(--ink);
}
</style>
