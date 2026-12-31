<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { asError } from '@/lib/bridge';
import { explain } from '@/lib/format';
import type { WordEditor } from './editor';
import { heading } from './layout';
import { portion } from './runs';
import { forget, fresh, keep, portable, readShelf, shelf, shelfProblem, type Kept } from './shelf';
import type { Block } from './review';

const { editor, kind, name, fromFile } = defineProps<{
  editor: WordEditor;
  kind: Kept['kind'];
  /** What the document is called now. */
  name: string;
  fromFile: boolean;
  disabled: boolean;
}>();
const emit = defineEmits<{ close: [] }>();
const { blocks, loaded, looks, current, insertItems, message } = editor;
const template = computed(() => kind === 'template');
const span = current();
const chosen = span.start !== span.end || span.from !== span.to;
/** The selected words, with whole paragraphs, tables and pictures between them. */
function selection(): Block[] {
  return blocks.value.slice(span.start, span.end + 1).map((b, i, all) => {
    const from = i ? 0 : span.from,
      to = i === all.length - 1 ? span.to : b.text.length;
    if (b.locked || b.table || b.picture || b.contents || (!from && to >= b.text.length)) return b;
    const runs = portion(b, from, to);
    return { ...b, text: b.text.slice(from, to), runs };
  });
}
const plan = computed(() =>
  template.value || chosen
    ? portable(template.value ? blocks.value : selection(), kind, loaded.value, looks, fromFile)
    : { blocks: [], left: [] },
);
const title = ref(kind === 'template' ? name.replace(/\.docx$/i, '') : ''),
  busy = ref(false),
  issue = ref(''),
  removing = ref<Kept>();
const items = computed(() => shelf.value.filter((i) => i.kind === kind));
const taken = computed(() => items.value.some((i) => i.name.toLowerCase() === title.value.trim().toLowerCase()));
const canKeep = computed(() => !busy.value && !!title.value.trim() && !!plan.value.blocks.length && !shelfProblem.value);
onMounted(readShelf);
async function run(work: () => Promise<void>) {
  if (busy.value) return;
  busy.value = true;
  issue.value = '';
  try {
    await work();
  } catch (e) {
    const p = explain(asError(e));
    issue.value = p.title + ' ' + p.next;
  } finally {
    busy.value = false;
  }
}
const save = () =>
  canKeep.value &&
  run(async () => {
    const word = title.value.trim();
    await keep(word, kind, plan.value.blocks, taken.value);
    issue.value = `Saved “${word}” on this computer.`;
  });
const remove = (item: Kept) =>
  run(async () => {
    removing.value = undefined;
    await forget(item.id);
  });
function insert(item: Kept) {
  emit('close');
  // A heading needs a look of its own where the document has no style for it.
  insertItems(fresh(item).map((b) => (b.heading && !looks.styled(b.heading) ? heading(b, b.heading) : b)));
  if (!message.value) message.value = `Inserted “${item.name}”. Undo to take it back.`;
}
</script>
<template>
  <ModalDialog :title="template ? 'Save as template' : 'Reusable text'" @close="emit('close')">
    <p v-if="template">Start new documents from it in Document Studio. The document itself is not changed or saved.</p>
    <p v-else>Save a passage once and insert it in any document.</p>
    <p v-if="shelfProblem" role="alert">{{ shelfProblem }}</p>
    <form v-if="template || chosen" @submit.prevent="save">
      <label
        >{{ template ? 'Name of the template' : 'Name for the selected text' }}
        <input v-model="title" class="input" maxlength="80" autofocus :aria-label="template ? 'Template name' : 'Text name'"
      /></label>
      <div v-if="plan.left.length" role="status">
        <strong>What can’t go along</strong>
        <ul>
          <li v-for="line of plan.left" :key="line">{{ line }}</li>
        </ul>
      </div>
      <p v-if="taken">This name is taken. Saving replaces the one from before.</p>
      <button class="btn primary" :disabled="!canKeep">{{ taken ? 'Replace' : 'Save' }}</button>
    </form>
    <p v-else>Select words in the document to save them here.</p>
    <p v-if="issue" role="status">{{ issue }}</p>
    <h3>{{ template ? 'Your templates' : 'Your texts' }}</h3>
    <ul v-if="items.length" class="list scroll">
      <li v-for="item of items" :key="item.id" class="row">
        <span class="grow clip" dir="auto">{{ item.name }}</span>
        <template v-if="removing?.id === item.id">
          <span>Remove for good?</span>
          <button type="button" class="btn" :disabled="busy" @click="removing = undefined">Keep</button>
          <button type="button" class="btn danger" :disabled="busy" @click="remove(item)">Remove</button>
        </template>
        <template v-else>
          <button
            v-if="!template"
            type="button"
            class="btn"
            :aria-label="'Insert ' + item.name"
            :disabled="disabled || busy"
            @click="insert(item)"
          >
            Insert
          </button>
          <button type="button" class="btn quiet" :aria-label="'Remove ' + item.name" :disabled="busy" @click="removing = item">
            Remove
          </button>
        </template>
      </li>
    </ul>
    <p v-else-if="!shelfProblem">Nothing is saved yet.</p>
    <div class="actions"><button type="button" class="btn" @click="emit('close')">Close</button></div>
  </ModalDialog>
</template>
<style scoped>
form,
label {
  display: grid;
  gap: 8px;
}
form .btn {
  justify-self: start;
}
h3 {
  font-size: 14px;
  font-weight: 600;
}
.list {
  max-height: 200px;
  overflow: auto;
  padding: 0;
  list-style: none;
}
.list li {
  gap: 8px;
  min-height: 40px;
}
</style>
