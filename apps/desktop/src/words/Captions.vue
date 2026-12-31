<script setup lang="ts">
import { computed, ref } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { words } from './clean';
import type { WordEditor } from './editor';
import { paragraph } from './layout';
import { captionKind } from './numbering';
import { note, pieceAt, spliceText } from './runs';

const props = defineProps<{ editor: WordEditor; disabled: boolean; reference: boolean }>();
const emit = defineEmits<{ close: [] }>();
const { blocks, current, mode, change, focus } = props.editor;
const snapshot = blocks.value,
  cursor = current(),
  body = snapshot[cursor.start];

type Kind = 'Figure' | 'Table';
const prefix = captionKind;
interface Choice {
  at: number;
  kind: Kind;
  title: string;
}
const objects: Choice[] = [],
  captions: Choice[] = [];
const count = { Figure: 0, Table: 0 },
  last = { Figure: -1, Table: -1 };
const unclear = new Set<Kind>();
// The caption paragraph, not a bookmark or a guess about a nearby drawing, is the reference target.
snapshot.forEach((b, at) => {
  if (b.hidden || b.contents) return;
  if (b.picture || b.table) {
    if (b.locked || b.ends || b.before !== undefined) return;
    const name = b.picture ? 'Picture' : 'Table';
    const sample = (b.picture?.description ?? b.text).slice(0, 80).trim();
    const title = `${name} · Paragraph ${at + 1}${sample ? ' · ' + sample : ''}`;
    objects.push({ at, kind: b.picture ? 'Figure' : 'Table', title });
    return;
  }
  const prior = b.before && prefix(b.before);
  if (prior) unclear.add(prior);
  const kind = prefix(b.text);
  if (!kind) return;
  const label = `${kind} ${++count[kind]}: `;
  if (
    !paragraph(b) ||
    b.heading ||
    b.list ||
    b.before !== undefined ||
    b.runs?.some((r) => r.field || r.picture) ||
    !b.text.startsWith(label) ||
    !b.text.slice(label.length).trim() ||
    /[\r\n]/.test(b.text)
  ) {
    unclear.add(kind);
    return;
  }
  last[kind] = at;
  captions.push({ at, kind, title: b.text });
});

const choices = props.reference ? captions : objects;
const at = ref(
  choices.length === 1 ? choices[0]!.at : (objects.find((o) => !props.reference && o.at === cursor.start)?.at ?? -1),
);
const selected = computed(() => choices.find((item) => item.at === at.value));
const title = ref(''),
  error = ref('');
const label = computed(() => {
  const item = selected.value;
  if (!item) return '';
  return props.reference ? item.title.split(':', 1)[0]! : `${item.kind} ${count[item.kind] + 1}`;
});
// A reference can outlive the last caption. Don't give its number to a different object.
const mentioned = computed(() => {
  const kind = selected.value?.kind;
  if (!kind) return false;
  const next = new RegExp(`\\b${kind}\\s+${count[kind] + 1}\\b`, 'i');
  return snapshot.some((b) => !b.hidden && (next.test(b.text) || (b.before && next.test(b.before))));
});
const canRefer =
  paragraph(body) &&
  !body.hidden &&
  body.before === undefined &&
  !prefix(body.text) &&
  cursor.start === cursor.end &&
  cursor.from === cursor.to &&
  cursor.from >= 0 &&
  cursor.from <= body.text.length &&
  !/[\uD800-\uDBFF]/.test(body.text.charAt(cursor.from - 1)) &&
  !body.runs?.some((r) => r.field || r.picture || (!r.text && note(r))) &&
  !pieceAt(body, Math.max(0, cursor.from - 1)).link;
const problem = computed(() => {
  if (props.disabled || blocks.value !== snapshot) return 'The document changed. Close and try again.';
  if (mode.value === 'suggest') return 'Switch to Editing to add captions and cross-references.';
  const item = selected.value;
  if (item ? unclear.has(item.kind) : unclear.size) {
    return 'Check caption numbering. Use editable paragraphs like “Figure 1: River” or “Table 1: Depths”, in order without gaps or repeats.';
  }
  if (!choices.length) return props.reference ? 'Insert a caption first.' : 'Insert an editable picture or table first.';
  if (props.reference) {
    if (!canRefer) return 'Place the cursor in editable body text outside a caption or link, without selecting words.';
    return '';
  }
  if (!item) return '';
  if (captions.some((c) => c.at === item.at + 1)) return 'A caption already follows this item. Edit it on the page.';
  if (item.at < last[item.kind]) return `Choose an item after the last ${item.kind} caption. Existing numbers won’t change.`;
  if (mentioned.value) return `${label.value} is already mentioned. Check those references before using this number.`;
  if (words(title.value) !== title.value || /[\n\t]/.test(title.value)) return 'Use plain text on one line.';
  return '';
});
const ready = computed(() => !problem.value && !!selected.value && (props.reference || !!title.value));
function apply() {
  if (!ready.value) return;
  const next = snapshot.slice();
  let index = at.value + 1,
    offset;
  if (props.reference && body) {
    index = cursor.start;
    const before = /\S/.test(body.text.charAt(cursor.from - 1)) ? ' ' : '';
    const after = /[\p{L}\p{N}]/u.test(body.text.charAt(cursor.from)) ? ' ' : '';
    const mark = before + label.value + after;
    const edited = spliceText(body, cursor.from, cursor.from, mark);
    if (prefix(edited.text)) {
      error.value = 'This would look like another caption. Add words before the cross-reference.';
      return;
    }
    next[index] = edited;
    offset = cursor.from + mark.length;
  } else next.splice(index, 0, { text: `${label.value}: ${title.value}`, locked: false });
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
  focus(index, offset);
}
</script>
<template>
  <ModalDialog :title="reference ? 'Cross-reference' : 'Insert caption'" @close="emit('close')">
    <form @submit.prevent="apply" @input="error = ''">
      <p>
        Captions and references are editable text. When paragraphs change place or go away, the numbers count from the front
        again. Cross-references in the text keep the number they show.
      </p>
      <label v-if="choices.length">
        {{ reference ? 'Refer to caption' : 'Place caption below' }}
        <select v-model="at" class="select" autofocus>
          <option disabled :value="-1">{{ reference ? 'Choose a caption' : 'Choose a picture or table' }}</option>
          <option v-for="item in choices" :key="item.at" :value="item.at">{{ item.title }}</option>
        </select>
      </label>
      <label v-if="!reference && choices.length">
        Caption text <input v-model.trim="title" class="input" aria-label="Caption text" maxlength="1024" required />
      </label>
      <p role="status" dir="auto">{{ problem || error || (label && !reference ? `${label}: ${title}` : label) }}</p>
      <div class="actions">
        <button type="button" class="btn" @click="emit('close')">Cancel</button>
        <button type="submit" class="btn primary" :disabled="!ready">
          {{ reference ? 'Insert cross-reference' : 'Insert caption' }}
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
  overflow-wrap: anywhere;
}
</style>
