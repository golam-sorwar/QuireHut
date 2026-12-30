<script setup lang="ts">
import { nextTick, ref, watch } from 'vue';
import ModalDialog from '../ModalDialog.vue';
import { previewPatch } from '@/lib/studio/patch';

const props = defineProps<{ source: string }>();
const emit = defineEmits<{ close: []; apply: [source: string, result: string] }>();
const format = ref('JSON Patch'),
  text = ref(''),
  result = ref(''),
  problem = ref(''),
  preview = ref<HTMLTextAreaElement>();
watch(
  [text, format, () => props.source],
  () => {
    result.value = '';
    problem.value = '';
  },
  { flush: 'sync' },
);
function review() {
  problem.value = '';
  try {
    result.value = previewPatch(props.source, text.value, format.value === 'Merge Patch');
    void nextTick(() => preview.value?.focus());
  } catch (e) {
    result.value = '';
    problem.value = e instanceof Error ? e.message : String(e);
  }
}
</script>

<template>
  <ModalDialog title="Paste a patch" @close="emit('close')" @keydown.stop>
    <div class="stack">
      <label
        >Format
        <select v-model="format" aria-label="Patch format">
          <option>JSON Patch</option>
          <option>Merge Patch</option>
        </select>
      </label>
      <p class="hint">
        {{
          format === 'Merge Patch'
            ? 'Arrays are replaced in full. A null field deletes the key. A non-object replaces the whole input.'
            : 'Use up to 256 operations: add, remove, replace, test, move or copy. Use “from” for the source path of a move or copy. Copied values can total up to 64 KiB.'
        }}
        Input and patch can each be up to 64 KiB.
      </p>
      <textarea
        v-model="text"
        class="input"
        rows="5"
        autofocus
        aria-label="Patch text"
        spellcheck="false"
        autocapitalize="off"
        autocomplete="off"
        autocorrect="off"
      />
      <p v-if="problem" role="alert" class="bad">{{ problem }}</p>
      <p v-else-if="result && result === source" role="status">No changes.</p>
      <template v-else-if="result">
        <span>New input · compact JSON</span>
        <textarea ref="preview" class="input" rows="5" readonly aria-label="Patched input" :value="result" />
      </template>
      <div class="actions">
        <button type="button" @click="emit('close')">Cancel</button>
        <button
          v-if="result && result !== source"
          type="button"
          class="accent"
          aria-label="Apply patch"
          @click="emit('apply', source, result)"
        >
          Apply patch
        </button>
        <button v-else type="button" class="accent" aria-label="Preview patch" :disabled="!text.trim()" @click="review">
          Preview patch
        </button>
      </div>
    </div>
  </ModalDialog>
</template>

<style scoped>
textarea {
  font-family: ui-monospace, monospace;
}
</style>
