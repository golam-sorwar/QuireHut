<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, shallowRef } from 'vue';
import type { MarkdownOpened } from '@/bindings/MarkdownOpened';
import type { NoteFile } from '@/bindings/NoteFile';
import AppIcon from '@/components/AppIcon.vue';
import EmptyScreen from '@/components/work/EmptyScreen.vue';
import { ask, Desk } from '@/lib/markdown/desk';
import { report } from '@/lib/store';
import PrintPreview from '@/markdown/PrintPreview.vue';
import PublishDialog from '@/markdown/PublishDialog.vue';
import { nameOf, notebook } from '../notebook';
import { together } from './words';
/** Prints notes or saves them as PDF, Word or a web page. Works on a copy, so that no note can change by it. */
const props = defineProps<{ notes: readonly string[]; pages: boolean; visible: boolean }>();
const emit = defineEmits<{ close: [] }>();
const desk = shallowRef<Desk>(),
  other = ref(!props.pages);
let gone = false;
onMounted(async () => {
  try {
    const notes: NoteFile[] = [];
    while (notes.length < props.notes.length) {
      const ids = props.notes.slice(notes.length, notes.length + 200),
        some = await notebook<NoteFile[]>({ act: 'readMany', ids });
      if (!some.length) break;
      notes.push(...some);
    }
    const name = (notes.length === 1 ? nameOf(notes[0]!) : 'Notes').slice(0, 150) + '.md';
    const opened = new Desk(await ask<MarkdownOpened>({ act: 'new', name, text: together(notes) }));
    if (gone) return opened.close();
    await notebook({ act: 'place', session: opened.session });
    opened.allowed.value++;
    desk.value = opened;
  } catch (e) {
    report(e);
    emit('close');
  }
});
onBeforeUnmount(() => {
  gone = true;
  desk.value?.close();
});
</script>
<template>
  <PublishDialog
    v-if="other && desk"
    :desk="desk"
    :pdf="!pages"
    @close="
      other = false;
      if (!pages) emit('close');
    "
    @fix="other = false"
  />
  <section v-if="pages" class="share" aria-label="Print or save as PDF">
    <button type="button" class="btn quiet" @click="emit('close')"><AppIcon name="left" :size="18" />Back to the notes</button>
    <EmptyScreen v-if="!desk" kind="loading" sentence="Making the pages…" />
    <PrintPreview v-else :desk="desk" :visible="visible" @fix="emit('close')" @other="other = true" />
  </section>
</template>
<style scoped>
.share {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
  background: var(--canvas);
}
.share > .btn {
  align-self: flex-start;
  margin: 4px 8px;
}
.share > :deep(.print) {
  flex: 1;
  min-height: 0;
}
</style>
