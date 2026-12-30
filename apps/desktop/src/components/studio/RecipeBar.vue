<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { readRecipe, stepLimit, type Recipe, type RecipePreview, type Step } from '@/lib/studio/transform';
import ModalDialog from '../ModalDialog.vue';

const props = defineProps<{ preview: RecipePreview | null; lists: { label: string; count: number }[] }>();
const emit = defineEmits<{ copy: [text: string] }>();
const text = defineModel<string>({ required: true });
// Only this form writes the draft. It can be incomplete while someone is typing.
const draft = ref<Recipe>(JSON.parse(text.value));
watch(draft, () => (text.value = JSON.stringify(draft.value)), { deep: true });
const incoming = ref<string>(),
  problem = ref('');
const labels = { expand: 'Expand list', unpack: 'Unpack object', remove: 'Remove field' };
const choices = computed(() => props.preview?.choices ?? []);
const suggestions = computed(() => choices.value.filter((field): field is typeof field & Step => !!field.op));
const steps = computed(() => draft.value.steps ?? []);

function addStep(event: Event) {
  const select = event.target as HTMLSelectElement;
  const { from, op } = suggestions.value.find((field) => field.from === select.value) ?? { from: '', op: 'expand' };
  (draft.value.steps ??= []).push({ from, op });
  select.selectedIndex = 0;
}
function move(index: number) {
  const list = steps.value;
  list.splice(index - 1, 2, list[index]!, list[index - 1]!);
}
function remove(index: number) {
  steps.value.splice(index, 1);
  if (!steps.value.length) delete draft.value.steps;
}
function add(event: Event) {
  const select = event.target as HTMLSelectElement;
  const field = choices.value[select.selectedIndex - 1];
  if (field) draft.value.fields.push({ from: field.from, name: field.name });
  select.selectedIndex = 0;
}
function choose(event: Event) {
  const select = event.target as HTMLSelectElement;
  draft.value.records = select.value;
  select.selectedIndex = 0;
}
function load() {
  try {
    draft.value = readRecipe(incoming.value ?? '');
    incoming.value = undefined;
  } catch (e) {
    problem.value = e instanceof Error ? e.message : String(e);
  }
}
</script>

<template>
  <div class="bar options" role="group" aria-label="Transform recipe">
    <label
      >Record path
      <input v-model="draft.records" maxlength="2048" autocomplete="off" aria-label="Record path" placeholder="$.orders[*].items"
    /></label>
    <select aria-label="Choose a record list" @change="choose">
      <option disabled selected>Choose a record list…</option>
      <option value="$">Whole input</option>
      <option v-for="list in lists" :key="list.label" :value="list.label">{{ list.label }} ({{ list.count }})</option>
    </select>
    <select aria-label="Add step" :disabled="steps.length >= stepLimit" @change="addStep">
      <option disabled selected>Add step…</option>
      <option value="">Enter a path…</option>
      <option v-for="step in suggestions" :key="step.from" :value="step.from">{{ labels[step.op] }} · {{ step.from }}</option>
    </select>
    <button @click="emit('copy', text)">Copy recipe</button>
    <button
      aria-haspopup="dialog"
      @click="
        incoming = '';
        problem = '';
      "
    >
      Paste recipe…
    </button>
    <div v-for="(step, i) in steps" :key="i" class="mapping">
      <label
        >Step {{ i + 1 }}
        <select v-model="step.op" :aria-label="'Step ' + (i + 1)">
          <option v-for="(label, op) in labels" :key="op" :value="op">{{ label }}</option>
        </select>
      </label>
      <input v-model="step.from" :aria-label="'Step path ' + (i + 1)" maxlength="512" autocomplete="off" placeholder="/items" />
      <button :aria-label="'Move step ' + (i + 1) + ' up'" :disabled="!i" @click="move(i)">Move up</button>
      <button :aria-label="'Remove step ' + (i + 1)" @click="remove(i)">Remove</button>
      <span class="hint">{{
        step.op === 'expand'
          ? 'One record per item. Empty lists are skipped.'
          : step.op === 'unpack'
            ? 'Move the fields up one level.'
            : 'Drop this field from each record.'
      }}</span>
    </div>
    <select aria-label="Add from first record" :disabled="!choices.length || draft.fields.length >= 32" @change="add">
      <option disabled selected>Add from first record…</option>
      <option v-for="field in choices" :key="field.from" :value="field.from">{{ field.from }}</option>
    </select>
    <button :disabled="draft.fields.length >= 32" @click="draft.fields.push({ from: '', name: '' })">Add field</button>
    <span class="hint">{{
      draft.fields.length
        ? 'Only mapped fields are kept. Use /customer/name for a nested field.'
        : 'Keep all remaining fields or choose the ones to keep.'
    }}</span>
    <div v-for="(field, i) in draft.fields" :key="i" class="mapping">
      <label
        >{{ i + 1 }}. From
        <input
          v-model="field.from"
          :aria-label="'Field path ' + (i + 1)"
          maxlength="512"
          autocomplete="off"
          placeholder="/customer/name"
      /></label>
      <label
        >As
        <input
          v-model="field.name"
          :aria-label="'Output name ' + (i + 1)"
          maxlength="128"
          autocomplete="off"
          placeholder="Customer"
      /></label>
      <button :aria-label="'Remove field ' + (i + 1)" @click="draft.fields.splice(i, 1)">Remove</button>
    </div>
  </div>
  <ModalDialog v-if="incoming !== undefined" title="Paste recipe" @close="incoming = undefined" @keydown.stop>
    <div class="stack">
      <p>Replace the current path, steps and field names. The input stays unchanged.</p>
      <textarea
        v-model="incoming"
        class="input"
        rows="5"
        aria-label="Recipe JSON"
        autofocus
        spellcheck="false"
        autocomplete="off"
        @input="problem = ''"
      />
      <p v-if="problem" class="bad" role="alert">{{ problem }}</p>
      <div class="actions">
        <button @click="incoming = undefined">Cancel</button>
        <button class="accent" :disabled="!incoming.trim()" @click="load">Load recipe</button>
      </div>
    </div>
  </ModalDialog>
</template>

<style scoped>
.options {
  border-top: 1px solid var(--line);
  max-height: min(220px, 30vh);
  overflow: auto;
}
.mapping {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--gap-1);
  flex-basis: 100%;
}
.options .mapping label {
  max-width: 100%;
  white-space: nowrap;
  padding-block: 0;
}
.mapping select {
  min-width: 0;
  width: 11em;
}
.options > select {
  width: min(100%, 15em);
}
.hint {
  color: var(--muted);
}
</style>
