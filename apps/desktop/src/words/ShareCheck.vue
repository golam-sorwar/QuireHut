<script setup lang="ts">
import { computed } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import type { WordEditor } from './editor';
import { documentFields, edgeWords } from './fields';
import { aboutOf, impersonal, namesIn, putAbout } from './privacy';
import type { Block } from './review';

const { editor } = defineProps<{ editor: WordEditor }>();
const emit = defineEmits<{ close: []; review: [] }>();
const { blocks, loaded, draft, ready, focus, change, message } = editor;
const setup = computed(() => loaded.value?.setup);
const items = computed(() => {
  const fields = documentFields(blocks.value, setup.value);
  const check = (label: string, test: (b: Block) => boolean, extra = 0) => {
    let count = extra,
      first: number | undefined;
    blocks.value.forEach((b, i) => {
      if (!test(b)) return;
      count++;
      if (!b.hidden) first ??= i;
    });
    return { label, count, first };
  };
  return [
    check('Comments', (b) => !!b.comment, loaded.value?.notes?.length),
    check('Pending suggestions', (b) => b.before !== undefined),
    check('Hidden paragraphs', (b) => !!b.hidden),
    { label: 'Unfilled fields', count: fields.count, first: fields.first },
    check('Paragraphs with links', (b) => !b.hidden && !!b.runs?.some((r) => r.link)),
    check('Pictures without a description', (b) => !!b.picture && !b.picture.description.trim()),
    check('Other read-only blocks', (b) => b.locked && !b.hidden && b.before === undefined),
  ];
});
/** The same words often stand on several kinds of pages. */
const edges = computed(() => [
  ...new Set(
    edgeWords(blocks.value, setup.value)
      .map((text) => text.replace(/\s+/g, ' ').trim())
      .filter(Boolean),
  ),
]);
const about = computed(() => aboutOf(blocks.value, loaded.value));
const names = computed(() => (loaded.value?.about ? namesIn(about.value) : 0));
const people = computed(
  () =>
    new Set(
      [...blocks.value.filter((b) => b.comment || b.before !== undefined), ...(loaded.value?.notes ?? [])]
        .map((b) => b.author?.trim())
        .filter(Boolean),
    ).size,
);
const details = computed(() =>
  [
    ['Author', about.value.author],
    ['Last changed by', about.value.changedBy],
    ['Company', about.value.company],
    ['Manager', about.value.manager],
    ['Other details', about.value.custom ? String(about.value.custom) : ''],
  ].filter(([, value]) => value?.trim()),
);
function clearNames() {
  if (!ready.value) return;
  change(putAbout(blocks.value, impersonal(about.value)));
  message.value = 'Personal details cleared. Save a Word copy to keep it that way.';
}
function go(i: number) {
  emit('close');
  focus(i, 0);
}
</script>
<template>
  <ModalDialog title="Check before sharing" @close="emit('close')">
    <p>This checks the text, headers, footers and file details (metadata). Nothing is removed unless you ask for it.</p>
    <p v-if="draft.trim()">Add or clear your unfinished comment before saving.</p>
    <div v-for="item in items" :key="item.label" class="check">
      <span>{{ item.label }}: {{ item.count }}</span>
      <button
        v-if="item.first !== undefined"
        class="btn quiet"
        :aria-label="'Go to paragraph ' + (item.first + 1)"
        :disabled="!ready || !!draft.trim()"
        @click="go(item.first)"
      >
        Paragraph {{ item.first + 1 }}
      </button>
    </div>
    <section v-if="loaded?.about">
      <div class="check">
        <span>Personal details in the file: {{ names }}</span>
        <button v-if="names" type="button" class="btn quiet" :disabled="!ready || !!draft.trim()" @click="clearNames">
          Clear them
        </button>
      </div>
      <ul v-if="details.length">
        <li v-for="[name, value] of details" :key="name">{{ name }}: {{ value }}</li>
      </ul>
    </section>
    <p v-if="people">
      {{ people === 1 ? 'One name stands' : people + ' names stand' }} beside comments and suggestions. Accept, refuse or remove
      those to take the names away.
    </p>
    <section v-if="edges.length">
      <span>Headers and footers say:</span>
      <ul>
        <li v-for="text of edges.slice(0, 12)" :key="text" dir="auto">{{ text }}</li>
      </ul>
      <p v-if="edges.length > 12">{{ edges.length - 12 }} more are not shown here.</p>
    </section>
    <p v-if="items.some((i) => i.label === 'Other read-only blocks' && i.count)">
      Protected objects, such as charts and drawings, stay in the copy as they are. What is inside them can’t be checked here.
    </p>
    <p>
      Word keeps comments, proposed changes and hidden text. PDF and text use proposed wording. Read the saved copy before sending
      it.
    </p>
    <div class="actions">
      <button class="btn" @click="emit('review')">Open review</button>
      <button class="btn" autofocus @click="emit('close')">Close</button>
    </div>
  </ModalDialog>
</template>
<style scoped>
.check {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 8px;
  min-height: 32px;
}
ul {
  margin: 0;
  padding-left: 24px;
  max-height: 120px;
  overflow: auto;
  overflow-wrap: anywhere;
}
</style>
