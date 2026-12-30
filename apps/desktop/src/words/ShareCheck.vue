<script setup lang="ts">
import { computed } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import type { WordEditor } from './editor';
import { documentFields } from './fields';
import type { Block } from './review';

const { editor } = defineProps<{ editor: WordEditor }>();
const emit = defineEmits<{ close: []; review: [] }>();
const { blocks, loaded, draft, ready, focus } = editor;
const items = computed(() => {
  const fields = documentFields(blocks.value);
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
function go(i: number) {
  emit('close');
  focus(i, 0);
}
</script>
<template>
  <ModalDialog title="Check before sharing" @close="emit('close')">
    <p>
      This checks the current body, not file metadata, headers, footers or the contents of protected objects. Nothing is removed.
    </p>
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
</style>
