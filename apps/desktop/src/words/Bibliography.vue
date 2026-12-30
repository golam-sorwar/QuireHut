<script setup lang="ts">
import { computed, ref } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { words } from './clean';
import type { WordEditor } from './editor';
import { heading, paragraph } from './layout';
import { note, pieceAt, spliceText } from './runs';

const props = defineProps<{ editor: WordEditor; disabled: boolean }>();
const emit = defineEmits<{ close: [] }>();
const { blocks, current, mode, looks, change, focus } = props.editor;
const snapshot = blocks.value,
  cursor = current(),
  target = snapshot[cursor.start];

// Only the visible heading and numbered paragraphs travel with the file. Never rewrite a list to make it fit.
const headings = snapshot.filter((b) => !b.hidden && b.heading && b.text === 'References');
const start = headings.length ? snapshot.indexOf(headings[0]!) : snapshot.length;
const sources = snapshot.slice(start + 1);
const unfamiliar =
  headings.length > 1 ||
  headings.some((b) => !paragraph(b) || b.before !== undefined) ||
  sources.some(
    (b, i) => !paragraph(b) || b.hidden || b.heading || b.before !== undefined || !b.text.trimEnd().startsWith(`[${i + 1}] `),
  );
const canCite =
  cursor.start < start &&
  cursor.start === cursor.end &&
  cursor.from === cursor.to &&
  paragraph(target) &&
  !target.hidden &&
  target.before === undefined &&
  !/[\uD800-\uDBFF]/.test(target.text.charAt(cursor.from - 1)) &&
  !target.runs?.some((r) => r.field || r.picture || (!r.text && note(r))) &&
  !pieceAt(target, Math.max(0, cursor.from - 1)).link;
const choice = ref(0),
  title = ref(''),
  author = ref(''),
  year = ref(''),
  publisher = ref('');
const number = computed(() => choice.value || sources.length + 1);
const sentence = (s: string) => (s && !/[.!?…。！？]$/u.test(s) ? s + '.' : s);
const entry = computed(() => {
  const by = [author.value, year.value && `(${year.value})`].filter(Boolean).join(' ');
  return [sentence(by), sentence(title.value), publisher.value].filter(Boolean).join(' ');
});
const problem = computed(() => {
  if (props.disabled || blocks.value !== snapshot) return 'The document changed. Close and reopen Sources and references.';
  if (mode.value === 'suggest') return 'Switch to Editing to add references and citations.';
  if (choice.value || !title.value) return '';
  if (words(entry.value) !== entry.value) return 'Use plain text on one line for each field.';
  const duplicate = sources.findIndex((b, i) => b.text === `[${i + 1}] ${entry.value}`);
  return duplicate < 0 ? '' : `This source is already in the list. Choose [${duplicate + 1}] above.`;
});
const ready = computed(() => !problem.value && !!(choice.value || title.value));
const error = ref('');
function apply(cite: boolean) {
  if (!ready.value || (cite && !canCite)) return;
  if (!cite && choice.value) {
    emit('close');
    focus(start + choice.value);
    return;
  }
  const next = snapshot.slice();
  if (!choice.value) {
    if (!headings.length) next.push(heading({ text: 'References', locked: false }, 1, looks.styled(1)));
    next.push({ text: `[${number.value}] ${entry.value}`, locked: false });
  }
  let at = cursor.from;
  if (cite && target) {
    const before = /\S/.test(target.text.charAt(at - 1)) ? ' ' : '';
    const after = /[\p{L}\p{N}]/u.test(target.text.charAt(at)) ? ' ' : '';
    const mark = `${before}[${number.value}]${after}`;
    next[cursor.start] = spliceText(target, at, at, mark);
    at += mark.length;
  }
  const encoder = new TextEncoder();
  if (
    next.length > 10_000 ||
    next.reduce((n, b) => n + encoder.encode(b.text).length, 0) > 2 << 20 ||
    next.reduce((n, b) => n + (b.runs?.length ?? 0), 0) > 100_000
  ) {
    error.value = 'This would make the document too large. Shorten the text or remove some paragraphs.';
    return;
  }
  change(next);
  emit('close');
  if (cite) focus(cursor.start, at);
  else focus(next.length - 1);
}
</script>
<template>
  <ModalDialog title="Sources and references" @close="emit('close')">
    <template v-if="unfamiliar">
      <p>Keep one References heading at the end, followed only by editable paragraphs numbered [1], [2] and so on.</p>
      <div class="actions"><button class="btn" @click="emit('close')">Close</button></div>
    </template>
    <form v-else @submit.prevent="apply(false)" @input="error = ''">
      <p>
        Sources go under References at the end of this document. Edit them on the page. Numbers are plain text. When paragraphs
        change place or go away, the list counts from the front again. Citations in the text keep the number they show.
      </p>
      <label v-if="sources.length">
        Source
        <select v-model="choice" class="select" aria-label="Source">
          <option :value="0">New source</option>
          <option v-for="(source, i) in sources" :key="i" :value="i + 1">{{ source.text }}</option>
        </select>
      </label>
      <template v-if="!choice">
        <label
          >Source title <input v-model.trim="title" class="input" aria-label="Source title" maxlength="1024" autofocus required
        /></label>
        <div class="byline">
          <label
            >Author or organisation
            <input v-model.trim="author" class="input" aria-label="Author or organisation" maxlength="512"
          /></label>
          <label>Year <input v-model.trim="year" class="input" aria-label="Year" maxlength="16" /></label>
        </div>
        <label
          >Publisher or web address
          <input v-model.trim="publisher" class="input" aria-label="Publisher or web address" maxlength="2048"
        /></label>
      </template>
      <p v-if="choice || title" class="preview scroll" dir="auto">
        {{ choice ? sources[choice - 1]!.text : `[${number}] ${entry}` }}
      </p>
      <p v-if="problem || error" role="status">{{ problem || error }}</p>
      <p v-else-if="!canCite" class="muted">
        To cite, place the cursor in editable body text outside a link, without selecting words.
      </p>
      <div class="actions">
        <button type="button" class="btn" @click="emit('close')">Cancel</button>
        <button type="submit" class="btn" :disabled="!ready">{{ choice ? 'Edit on page' : 'Add reference' }}</button>
        <button type="button" class="btn primary" :disabled="!ready || !canCite" @click="apply(true)">
          {{ choice ? 'Cite' : 'Add and cite' }} [{{ number }}]
        </button>
      </div>
    </form>
  </ModalDialog>
</template>
<style scoped>
form,
label {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  min-width: 0;
  gap: var(--gap-1);
}
form {
  gap: var(--gap-3);
}
.byline {
  display: grid;
  grid-template-columns: 1fr 6em;
  gap: var(--gap-2);
}
.preview {
  max-height: 16vh;
  overflow: auto;
  overflow-wrap: anywhere;
  white-space: pre-wrap;
}
</style>
