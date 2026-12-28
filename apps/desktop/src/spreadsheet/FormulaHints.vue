<script setup lang="ts">
import { computed } from 'vue';
import { helpFor, references, suggestions } from './functions';
const props = defineProps<{ value: string }>();
const emit = defineEmits<{ choose: [value: string] }>();
const choices = computed(() => suggestions(props.value));
const help = computed(() => helpFor(props.value));
const parts = computed(() => references(props.value));
const coloured = computed(() => parts.value.some((t) => t.colour !== undefined));
</script>
<template>
  <div v-if="choices.length || coloured || help" class="formula-hints scroll">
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
    <p v-if="help" class="help">
      <code
        ><b>{{ help.name }}</b
        >(<template v-for="(part, i) in help.takes" :key="i"
          ><template v-if="i">, </template><mark v-if="i === help.at">{{ part }}</mark
          ><template v-else>{{ part }}</template></template
        >)</code
      >
      {{ help.use }}.
    </p>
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
  color: var(--ref-0);
}
[data-colour='1'] {
  color: var(--ref-1);
}
[data-colour='2'] {
  color: var(--ref-2);
}
[data-colour='3'] {
  color: var(--ref-3);
}
[data-colour='4'] {
  color: var(--ref-4);
}
.help {
  margin: 0;
  color: var(--muted);
}
.help code {
  color: var(--ink);
}
mark {
  color: inherit;
  font-weight: 650;
  background: var(--tint);
  border-radius: 3px;
  padding: 1px 3px;
}
</style>
