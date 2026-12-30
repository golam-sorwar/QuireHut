<script setup lang="ts">
import { computed, ref, useId, watch } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { settings } from '@/lib/store';
import type { WordEditor } from './editor';
import { documentFields, placeholder } from './fields';
import { contexts, findText, pageSize } from './find';
import { replaceMatches } from './review';

const props = defineProps<{ editor: WordEditor; disabled: boolean }>();
const emit = defineEmits<{ close: []; insert: [text: string] }>();
const { blocks, current, canFormat, selected, mode, message, change, span } = props.editor;
const names = computed(() => documentFields(blocks.value).names);
const list = useId(),
  name = ref(''),
  value = ref(''),
  page = ref(0);
const field = computed(() => placeholder(name.value));
const canInsert = computed(() => {
  const s = current(),
    b = selected.value;
  return (
    !props.disabled &&
    canFormat.value &&
    !b?.hidden &&
    s.start === s.end &&
    s.from === s.to &&
    !b?.runs?.some((p) => p.field || p.picture)
  );
});
const plan = computed(() => findText(blocks.value, field.value, value.value));
watch(plan, () => (page.value = 0));
const examples = computed(() => contexts(plan.value, 'edits', page.value));
const canFill = computed(() => !props.disabled && !!value.value.trim() && !!plan.value.changes && !plan.value.problem);
function fill() {
  if (!canFill.value) return;
  const { rows, query, replacement, changes } = plan.value;
  const next = blocks.value.slice(),
    suggest = mode.value === 'suggest';
  for (const { block, i, edits } of rows) {
    if (edits.length) next[i] = replaceMatches(block, query, replacement, suggest, settings.author, edits);
  }
  change(next);
  span.value = undefined;
  message.value = `${suggest ? 'Suggested' : 'Made'} ${changes} ${changes === 1 ? 'change' : 'changes'}. Undo to restore the fields.`;
  emit('close');
}
</script>
<template>
  <ModalDialog title="Repeated field" @close="emit('close')">
    <p>Insert the same name wherever you need it, for example [[Client]]. Filling replaces the visible fields with plain text.</p>
    <label
      >Field name
      <input v-model="name" class="input" :list="list" aria-label="Field name" autofocus maxlength="64" placeholder="Client"
    /></label>
    <datalist :id="list"><option v-for="item of names" :key="item" :value="item" /></datalist>
    <p v-if="name && !field" role="status">
      Start with a letter or number. Use letters, numbers, spaces, dots, underscores or hyphens.
    </p>
    <button class="btn" aria-label="Insert field" :disabled="!canInsert || !field" @click="emit('insert', field)">
      Insert field at cursor
    </button>
    <small v-if="!canInsert">Place the cursor in editable body text to insert a field.</small>
    <label>Field value <input v-model="value" class="input" aria-label="Field value" maxlength="4096" /></label>
    <p role="status">
      {{ plan.problem || `${plan.count} found · ${plan.readOnly} read-only · ${mode === 'suggest' ? 'Suggesting' : 'Editing'}` }}
    </p>
    <small
      >Exact names in body text only. Hidden text, headers and footers are not searched. Read-only matches stay as they
      are.</small
    >
    <div v-if="value && canFill" class="examples scroll">
      <p v-for="hit of examples" :key="hit.i + ':' + hit.at" dir="auto">
        {{ hit.before }}<del>{{ hit.text }}</del
        ><ins>{{ value }}</ins
        >{{ hit.after }}
      </p>
    </div>
    <div v-if="canFill && plan.changes > pageSize" class="actions">
      <button class="btn" :disabled="!page" @click="page--">Previous</button>
      <span role="status">{{ page + 1 }} / {{ Math.ceil(plan.changes / pageSize) }}</span>
      <button class="btn" :disabled="(page + 1) * pageSize >= plan.changes" @click="page++">Next</button>
    </div>
    <div class="actions">
      <button class="btn" @click="emit('close')">Cancel</button>
      <button class="btn primary" :disabled="!canFill" @click="fill">Fill all ({{ canFill ? plan.changes : 0 }})</button>
    </div>
  </ModalDialog>
</template>
<style scoped>
label {
  display: grid;
  gap: 4px;
  margin: 8px 0;
}
small {
  display: block;
  color: var(--muted);
}
.examples {
  max-height: 22vh;
  overflow: auto;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
</style>
