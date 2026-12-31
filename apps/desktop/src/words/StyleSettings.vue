<script setup lang="ts">
import { computed, ref, shallowRef } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { asError, call } from '@/lib/bridge';
import { explain } from '@/lib/format';
import type { WordEditor } from './editor';
import { fonts } from './formatting';
import { directToLook, display, mergeLook, paragraph, type Appearance } from './layout';
import { exact, levels, restyled, styleNow, stylingOf, toAppearance } from './restyle';
import type { Review, Styling } from './review';

const { editor } = defineProps<{ editor: WordEditor }>();
const emit = defineEmits<{ close: [] }>();
const { blocks, loaded, selected, looks, ready, change, message } = editor;
const nameOf = (level: number) => (level ? 'Heading ' + level : 'Normal text');
/** A file can keep a style in a way that is not changed here. Two styles with one name would be worse. */
const fixed = (l: number) => !!loaded.value?.styles?.fixed?.includes(l);
const free = levels.filter((l) => !fixed(l));
const first = paragraph(selected.value) ? Math.min(6, selected.value.heading ?? 0) : 0;
const level = ref(fixed(first) ? (free[0] ?? 0) : first);
/** Only what was changed here. The rest of each style stays as it is. */
const wanted = shallowRef<Styling>({});
const before = computed(() => styleNow(blocks.value, loaded.value?.styles, level.value));
const look = computed<Appearance>(() => ({ ...before.value, ...wanted.value[level.value] }));
const names = computed(() => [...new Set([...fonts, ...(look.value.font ? [look.value.font] : [])])]);
const issue = ref(''),
  busy = ref(false);
function put(style: Appearance) {
  wanted.value = { ...wanted.value, [level.value]: { ...wanted.value[level.value], ...style } };
}
function number(key: 'size' | 'before' | 'after', event: Event) {
  const input = event.target as HTMLInputElement,
    n = input.valueAsNumber;
  if (!input.validity.valid || !Number.isFinite(n)) {
    const now = look.value[key];
    input.value = now === undefined ? '' : String(key === 'size' ? now : now / 20);
    return;
  }
  put({ [key]: key === 'size' ? Math.round(n) : Math.round(n * 20) });
}
/** The style takes over how the paragraph at the cursor looks now. */
const chosen = computed(() => (paragraph(selected.value) && !selected.value.list ? selected.value : undefined));
function fromParagraph() {
  const b = chosen.value;
  if (!b) return;
  const first = b.runs?.[0],
    origin = first ? first.origin : b.origin,
    known = looks.of(b);
  const base = mergeLook(known?.para, origin === undefined ? undefined : known?.runs?.[origin]);
  const own = mergeLook(directToLook(exact(b.format, base)), directToLook(exact(first?.format, base)));
  put(toAppearance(mergeLook(base, own)));
}
async function fromDocument() {
  if (busy.value) return;
  busy.value = true;
  issue.value = '';
  try {
    const [file] = await call('pickFiles', { many: false, kinds: ['document'], only: ['docx'] });
    if (!file) return;
    const doc = (await call('runTool', { kind: 'words.read', handles: [file.handle], params: {} })) as Review;
    const all = Object.entries(stylingOf(doc.styles)),
      usable = all.filter(([l]) => !fixed(+l)),
      found: Styling = Object.fromEntries(usable),
      count = usable.length;
    if (count) wanted.value = { ...wanted.value, ...found };
    issue.value = count
      ? `Took ${count} ${count === 1 ? 'style' : 'styles'} from ${file.name}. Apply to use them here.`
      : all.length
        ? 'Its styles cannot be used here, because this document keeps its own.'
        : 'This document has no styles to use.';
  } catch (e) {
    const p = explain(asError(e));
    issue.value = p.title + ' ' + p.next;
  } finally {
    busy.value = false;
  }
}
const changed = computed(() =>
  Object.entries(wanted.value).some(([l, style]) => {
    const now = styleNow(blocks.value, loaded.value?.styles, +l);
    return Object.entries(style).some(([key, value]) => now[key as keyof Appearance] !== value);
  }),
);
function apply() {
  if (!changed.value || !ready.value) return;
  const known = loaded.value?.styles,
    full: Styling = {};
  for (const [l, style] of Object.entries(wanted.value))
    // A heading without a style in the file gets a whole one.
    full[+l] = +l && !known?.headings?.[+l] ? { ...styleNow(blocks.value, known, +l), ...style } : style;
  change(restyled(blocks.value, full, known));
  message.value = 'Styles changed. Words with a look of their own keep it.';
  emit('close');
}
const sample = computed(() => display({ text: '', locked: false, format: look.value }, looks.normal.value));
</script>
<template>
  <ModalDialog title="Styles" @close="emit('close')">
    <p>A change reaches every paragraph with the style. Words with a look of their own keep it.</p>
    <p v-if="free.length < levels.length" role="note">
      {{ free.length ? 'Some styles' : 'The styles' }} of this document cannot be changed here, because the file names them in its
      own way. Word does this in some languages.
    </p>
    <fieldset class="form" :disabled="!free.length">
      <label
        >Style
        <select v-model="level" class="input" aria-label="Style to change">
          <option v-for="l of levels" :key="l" :value="l" :disabled="fixed(l)">{{ nameOf(l) }}</option>
        </select></label
      >
      <label
        >Font
        <select
          class="input"
          aria-label="Font of the style"
          :value="look.font ?? ''"
          @change="put({ font: ($event.target as HTMLSelectElement).value })"
        >
          <option v-if="!look.font" value="" disabled>As before</option>
          <option v-for="name of names" :key="name">{{ name }}</option>
        </select></label
      >
      <label
        >Size in points
        <input
          class="input"
          type="number"
          min="6"
          max="96"
          step="1"
          aria-label="Size of the style"
          :value="look.size ?? ''"
          @change="number('size', $event)"
      /></label>
      <label
        >Colour
        <input
          type="color"
          aria-label="Colour of the style"
          :value="'#' + (look.color ?? '000000').toLowerCase()"
          @change="put({ color: ($event.target as HTMLInputElement).value.slice(1).toUpperCase() })"
      /></label>
      <label
        >Alignment
        <select
          class="input"
          aria-label="Alignment of the style"
          :value="look.align ?? 'left'"
          @change="put({ align: ($event.target as HTMLSelectElement).value as 'left' })"
        >
          <option value="left">Left</option>
          <option value="center">Centre</option>
          <option value="right">Right</option>
          <option value="both">Justified</option>
        </select></label
      >
      <label
        >Line spacing
        <select
          class="input"
          aria-label="Line spacing of the style"
          :value="look.spacing ?? ''"
          @change="put({ spacing: Number(($event.target as HTMLSelectElement).value) })"
        >
          <option v-if="!look.spacing" value="" disabled>As before</option>
          <option v-else-if="![240, 276, 360, 480].includes(look.spacing)" :value="look.spacing">
            {{ (look.spacing / 240).toFixed(2) }}
          </option>
          <option :value="240">Single</option>
          <option :value="276">1.15</option>
          <option :value="360">1.5</option>
          <option :value="480">Double</option>
        </select></label
      >
      <label
        >Space before, in points
        <input
          class="input"
          type="number"
          min="0"
          max="72"
          step="1"
          aria-label="Space before the style"
          :value="look.before === undefined ? '' : look.before / 20"
          @change="number('before', $event)"
      /></label>
      <label
        >Space after, in points
        <input
          class="input"
          type="number"
          min="0"
          max="72"
          step="1"
          aria-label="Space after the style"
          :value="look.after === undefined ? '' : look.after / 20"
          @change="number('after', $event)"
      /></label>
    </fieldset>
    <fieldset class="row" :disabled="!free.length">
      <label v-for="key of ['bold', 'italic', 'underline'] as const" :key="key"
        ><input type="checkbox" :checked="!!look[key]" @change="put({ [key]: ($event.target as HTMLInputElement).checked })" />
        {{ { bold: 'Bold', italic: 'Italic', underline: 'Underline' }[key] }}</label
      >
    </fieldset>
    <p class="sample" :style="sample">{{ nameOf(level) }}</p>
    <div class="row">
      <button type="button" class="btn" :disabled="!chosen || !free.length" @click="fromParagraph">
        Use the look at the cursor
      </button>
      <button type="button" class="btn" :disabled="busy" @click="fromDocument">Take styles from a document</button>
    </div>
    <p v-if="issue" role="status">{{ issue }}</p>
    <div class="actions">
      <button type="button" class="btn" @click="emit('close')">Cancel</button>
      <button type="button" class="btn primary" :disabled="!changed || !ready || busy" @click="apply">Apply to all</button>
    </div>
  </ModalDialog>
</template>
<style scoped>
fieldset {
  padding: 0;
  border: none;
  min-width: 0;
}
.form {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px 12px;
}
.form label {
  display: grid;
  gap: 4px;
}
.row {
  flex-wrap: wrap;
  gap: 8px 16px;
}
.sample {
  overflow: hidden;
  max-height: 64px;
  padding: 8px 12px;
  color: #1a1d24;
  background: #ffffff;
  border: 1px solid #d5dce3;
  border-radius: 8px;
  overflow-wrap: anywhere;
}
</style>
