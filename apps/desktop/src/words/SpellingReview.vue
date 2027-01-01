<script setup lang="ts">
import { computed, nextTick, ref, shallowRef, useTemplateRef } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { settings } from '@/lib/store';
import type { WordEditor } from './editor';
import { findText } from './find';
import { replaceMatches } from './review';
import { spellingIssues } from './spelling';

const { editor } = defineProps<{ editor: WordEditor }>();
const emit = defineEmits<{ close: [] }>();
const { blocks, ready, draft, mode, span, focus, replace } = editor;
const original = blocks.value;
const ignored = new Set<string>();
const issues = spellingIssues(original, ignored);
const close = useTemplateRef<HTMLButtonElement>('close');
const problem = ref('');
const changed = ref(0);
const suggest = mode.value === 'suggest';
function next() {
  const hit = issues.next().value;
  if (!hit) return;
  const { i, at, word } = hit;
  const text = blocks.value[i]!.text;
  // Every accepted correction in this paragraph precedes the next word.
  const from = at + text.length - original[i]!.text.length,
    to = from + word.length;
  return {
    ...hit,
    from,
    to,
    snapshot: blocks.value,
    left: text.slice(Math.max(0, from - 36), from),
    right: text.slice(to, to + 36),
  };
}
const item = shallowRef(next());
const stale = computed(() => item.value && (blocks.value !== item.value.snapshot || (mode.value === 'suggest') !== suggest));
const disabled = computed(() => !ready.value || !!draft.value.trim() || stale.value);
function act(action: 'ignore' | 'all' | 'replace' | 'go') {
  if (!item.value || disabled.value) return;
  const { i, word, replacement, from, to } = item.value;
  if (action === 'go') {
    emit('close');
    focus(i, from, to);
    return;
  }
  if (action === 'all') ignored.add(word.toLowerCase());
  if (action === 'replace') {
    const plan = findText(blocks.value, word, replacement, true, true, { start: i, end: i, from, to });
    if (plan.problem || plan.rows[0]?.edits[0] !== from) {
      problem.value = plan.problem || 'This word cannot be changed. Skip it to continue.';
      return;
    }
    replace(i, replaceMatches(blocks.value[i]!, word, replacement, suggest, settings.author, [from]));
    span.value = undefined;
    changed.value++;
  }
  problem.value = '';
  item.value = next();
  if (!item.value) void nextTick(() => close.value?.focus());
}
</script>
<template>
  <ModalDialog title="Check spelling" @close="emit('close')">
    <p>Checks a short list of common English typos on this computer. This is not a full dictionary.</p>
    <div role="status" aria-atomic="true">
      <p v-if="stale">The document or writing mode changed. Close and check again.</p>
      <template v-else-if="item">
        <p>Paragraph {{ item.i + 1 }}</p>
        <p class="context" dir="auto">
          {{ item.left }}<del>{{ item.word }}</del
          >{{ item.right }}
        </p>
        <p>
          Suggestion: <ins>{{ item.replacement }}</ins>
        </p>
        <p v-if="problem">{{ problem }}</p>
      </template>
      <p v-else>No more matches on this list.</p>
      <p v-if="changed">{{ suggest ? 'Suggested' : 'Changed' }}: {{ changed }}. Use Undo to go back one step.</p>
    </div>
    <small
      >Only editable body paragraphs without comments or pending suggestions. Skips links, fields, footnotes, endnotes and words
      split across styles.</small
    >
    <div v-if="item && !stale" class="actions">
      <button class="btn" :disabled="disabled" @click="act('go')">Go to word</button>
      <button class="btn" :disabled="disabled" @click="act('ignore')">Ignore once</button>
      <button class="btn" :disabled="disabled" @click="act('all')">Ignore all in this check</button>
    </div>
    <div class="actions">
      <button ref="close" class="btn" @click="emit('close')">Close</button>
      <button v-if="item && !stale" class="btn primary" :disabled="disabled || !!problem" @click="act('replace')">
        {{ suggest ? 'Suggest change' : 'Replace' }}
      </button>
    </div>
  </ModalDialog>
</template>
<style scoped>
.context {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  margin: var(--gap-2) 0;
}
del {
  color: var(--red);
}
ins {
  color: var(--green);
}
small {
  color: var(--muted);
}
</style>
