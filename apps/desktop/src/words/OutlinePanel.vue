<script setup lang="ts">
import { computed, ref } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { settings } from '@/lib/store';
import type { WordEditor } from './editor';
import { paragraph } from './layout';
import { replaceMatches } from './review';

const props = defineProps<{ editor: WordEditor }>();
const { blocks, index, ready, message, mode, change, focus } = props.editor;
const query = ref(''),
  replacement = ref(''),
  confirmation = ref(false);
const list = computed(() =>
  blocks.value
    .map((block, i) => ({ block, i }))
    .filter(({ block, i }) => (query.value ? block.text.toLowerCase().includes(query.value.toLowerCase()) : block.heading || !i)),
);
const replaceCount = computed(() =>
  query.value ? blocks.value.reduce((sum, b) => sum + (paragraph(b) ? b.text.split(query.value).length - 1 : 0), 0) : 0,
);
function replaceAll() {
  if (!query.value || !replaceCount.value) return;
  const q = query.value;
  confirmation.value = false;
  const encoder = new TextEncoder();
  const total = blocks.value.reduce((sum, b) => sum + encoder.encode(b.text).length, 0);
  if (total + replaceCount.value * (encoder.encode(replacement.value).length - encoder.encode(q).length) > 2 << 20) {
    message.value = 'This replacement would make the document too large. Try a shorter replacement.';
    return;
  }
  change(blocks.value.map((b) => replaceMatches(b, q, replacement.value, mode.value === 'suggest', settings.author)));
}
</script>
<template>
  <aside class="outline scroll">
    <h2>Outline</h2>
    <input v-model.trim="query" type="search" class="input" placeholder="Find text" aria-label="Find text" />
    <template v-if="query"
      ><input v-model="replacement" type="text" aria-label="Replace with" class="input" placeholder="Replace with" /><button
        class="btn"
        :disabled="!replaceCount || !ready"
        @click="confirmation = true"
      >
        Replace all ({{ replaceCount }})</button
      ><small>Exact case · Editable text</small></template
    >
    <button v-for="{ block, i } of list" :key="i" class="entry clip" :aria-current="index === i" @click="focus(i)">
      {{ block.text.slice(0, 80) || 'Paragraph ' + (i + 1) }}
    </button>
    <span v-if="!list.length && query" class="muted">No matches.</span>
  </aside>
  <ModalDialog v-if="confirmation" title="Replace matching text?" @close="confirmation = false"
    ><p>
      Change {{ replaceCount }} occurrences of “{{ query }}” in editable paragraphs.
      {{ replacement ? 'Use “' + replacement + '” instead.' : 'Remove the matching text.' }}
    </p>
    <div class="row">
      <button class="btn" @click="confirmation = false">Cancel</button
      ><button class="btn primary" @click="replaceAll">Replace</button>
    </div></ModalDialog
  >
</template>
<style scoped>
.outline {
  flex: none;
  width: 176px;
  padding: 16px 10px;
  overflow: auto;
  border-right: 1px solid var(--line);
  background: color-mix(in srgb, var(--sunken) 25%, var(--panel));
}
h2 {
  font-size: 14px;
  padding: 6px 9px;
  border-radius: 7px;
  background: var(--sunken);
  margin: 0 0 9px;
}
small {
  font-size: 12px;
  color: var(--muted);
  display: block;
}
.outline .input {
  width: 100%;
  margin: 8px 0;
}
.entry {
  display: block;
  width: 100%;
  border-radius: 7px;
  color: var(--ink);
  text-align: left;
  background: none;
  border: 0;
  padding: 8px 10px;
  max-width: 100%;
  font-weight: 600;
}
.entry[aria-current='true'] {
  color: var(--blue);
  background: color-mix(in srgb, var(--blue) 12%, var(--panel));
}
@container (max-width:980px) {
  .outline {
    width: 150px;
    padding: 12px;
  }
}
@container (max-width:740px) {
  .outline {
    width: 100%;
    max-height: 27%;
    padding: 8px;
  }
}
</style>
