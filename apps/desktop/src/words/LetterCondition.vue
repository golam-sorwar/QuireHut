<script lang="ts">
export function readCondition(text: string) {
  return /^\{\{#(if|unless) \{([^{}\r\n]+)\}=([^{}\r\n]*)\}\}/.exec(text);
}
</script>
<script setup lang="ts">
import { computed, ref, watch } from 'vue';
const props = defineProps<{ text: string; headers: string[]; hidden: string[] }>();
const emit = defineEmits<{ change: [text: string] }>();
const current = computed(() => readCondition(props.text));
const body = computed(() => props.text.slice(current.value?.[0].length ?? 0));
const column = ref(''),
  comparison = ref('if'),
  value = ref('');
watch(
  [() => current.value?.[0], () => props.headers],
  () => {
    column.value = current.value?.[2] ?? props.headers.find((h) => !props.hidden.includes(h)) ?? props.headers[0] ?? '';
    comparison.value = current.value?.[1] ?? 'if';
    value.value = current.value?.[3] ?? '';
  },
  { immediate: true },
);
const invalid = computed(
  () => !props.headers.includes(column.value) || /[{}\r\n]/.test(column.value + value.value) || value.value.length > 128,
);
const details = ref<HTMLDetailsElement>();
function set(remove: boolean) {
  if (!remove && invalid.value) return;
  emit('change', remove ? body.value : `{{#${comparison.value} {${column.value}}=${value.value}}}` + body.value);
  if (details.value) {
    details.value.open = false;
    details.value.querySelector('summary')?.focus();
  }
}
</script>
<template>
  <details ref="details">
    <summary tabindex="0">{{ current ? 'Edit paragraph condition' : 'Add paragraph condition' }}</summary>
    <label
      >Include this paragraph when
      <select v-model="column" class="input" aria-label="Condition column">
        <option v-for="key in headers" :key="key" :value="key">{{ key }}{{ hidden.includes(key) ? ' (hidden)' : '' }}</option>
      </select>
    </label>
    <select v-model="comparison" class="input" aria-label="Condition comparison">
      <option value="if">is exactly</option>
      <option value="unless">is not</option>
    </select>
    <input v-model="value" class="input" aria-label="Condition value" placeholder="Blank" maxlength="128" />
    <small>Leave empty to check for a blank cell. Matches are case-sensitive. The condition becomes part of the template.</small>
    <small v-if="invalid" role="alert">Choose a column and use up to 128 characters without braces or line breaks.</small>
    <button type="button" class="btn" :disabled="invalid" @click="set(false)">Set condition</button>
    <button v-if="current" type="button" class="btn" @click="set(true)">Remove condition</button>
  </details>
</template>
<style scoped>
details,
small,
label {
  display: block;
  margin: var(--gap-2) 0;
}
details summary {
  display: list-item;
  cursor: pointer;
}
.input {
  width: 100%;
  margin: 4px 0;
}
</style>
