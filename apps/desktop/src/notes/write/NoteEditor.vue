<script setup lang="ts">
import { computed, ref, useTemplateRef } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import AppIcon from '@/components/AppIcon.vue';
import EmptyScreen from '@/components/work/EmptyScreen.vue';
import NoticeLine from '@/components/work/NoticeLine.vue';
import SourceEditor from '@/markdown/SourceEditor.vue';
import NoteLinks from '../links/NoteLinks.vue';
import NotePreview from '../NotePreview.vue';
import NoteReminder from '../reminders/NoteReminder.vue';
import { nameOf, type useDraft } from '../notebook';
import type { Writing } from './writing';
/** The open note: its title, its tags, the text and what it is linked with. */
const props = defineProps<{
  draft: ReturnType<typeof useDraft>;
  writing: Writing;
  notes: NoteFile[];
  deleted?: NoteFile;
  busy: boolean;
}>();
const emit = defineEmits<{ open: [id: string]; leave: []; due: [ids: string[]]; done: [ids: string[]] }>();
const { note, desk, change, save, copied, failure, tags, setTags } = props.draft;
const { preview, field, focus, pasteError, paste, addItem, switchMode } = props.writing;
const heading = useTemplateRef<HTMLInputElement>('heading');
const links = ref<InstanceType<typeof NoteLinks> | null>(null);
const reminder = ref<InstanceType<typeof NoteReminder> | null>(null);
const source = (el: unknown) => (field.value = el as InstanceType<typeof SourceEditor> | null);
const name = computed(() => (note.value ? nameOf(note.value) : props.deleted ? 'Deleted note' : 'Note'));
function key(e: KeyboardEvent) {
  links.value?.key(e);
  if (e.defaultPrevented) return;
  if (e.key === 'Escape' && !e.isComposing && !desk.value?.extras.value.length) {
    e.preventDefault();
    emit('leave');
  }
}
defineExpose({ title: () => heading.value?.focus(), reminder });
</script>
<template>
  <article :inert="busy" :aria-label="name">
    <template v-if="note && desk">
      <NoticeLine
        v-if="copied"
        tone="info"
        message="Saved a copy. The original is unchanged."
        :action="{ label: 'Dismiss', run: () => (copied = false) }"
      />
      <NoticeLine
        v-if="failure"
        tone="failed"
        :message="failure + '. Your draft is still here. Try Save again or make a copy.'"
        :action="{ label: 'Save as new note', run: () => save(true) }"
      />
      <NoticeLine
        v-if="pasteError"
        tone="check"
        :message="pasteError"
        :action="{ label: 'Dismiss', run: () => (pasteError = '') }"
      />
      <input
        ref="heading"
        class="title"
        :value="note.title"
        aria-label="Title"
        placeholder="Untitled"
        maxlength="240"
        @input="change({ title: ($event.target as HTMLInputElement).value })"
        @keydown.enter="focus()"
      />
      <label class="row tags"
        ><AppIcon name="tag" :size="17" />Tags<input
          class="grow"
          :value="tags"
          aria-label="Tags"
          placeholder="Separate tags with commas"
          @input="setTags(($event.target as HTMLInputElement).value)"
      /></label>
    </template>
    <NoteReminder ref="reminder" :note="note ?? null" :save="save" @due="emit('due', $event)" @done="emit('done', $event)" />
    <template v-if="note && desk">
      <NotePreview v-if="preview" :key="desk.session" :desk="desk" @edit="switchMode" />
      <SourceEditor
        v-else
        :ref="source"
        :key="desk.session"
        :desk="desk"
        :size="15"
        :leading="1.6"
        :typewriter="false"
        :focusing="false"
        :hits="[]"
        :hit="-1"
        :troubles="[]"
        @pasted="paste"
        @key="key"
      />
      <button type="button" class="btn quiet add-item" @click="addItem"><AppIcon name="plus" :size="16" />Add an item</button>
      <p v-if="!preview" class="leave muted">Press Esc to return to the note controls.</p>
    </template>
    <div v-else-if="deleted" class="deleted scroll selectable">
      <h2>{{ nameOf(deleted) }}</h2>
      <p>{{ deleted.text }}</p>
    </div>
    <EmptyScreen v-else sentence="Open a note or choose New note to start writing." />
    <NoteLinks
      v-if="note"
      ref="links"
      :notes="notes"
      :desk="desk"
      :note="note"
      :save="save"
      @open="emit('open', $event)"
      @focus="focus()"
      @links="change({ links: $event })"
    />
  </article>
</template>
<style scoped>
article {
  display: flex;
  min-height: 0;
  min-width: 0;
  flex-direction: column;
  background: var(--panel);
  border-left: 1px solid var(--line);
  overflow: auto;
  padding-inline: max(0px, calc((100% - 708px) / 2));
  --reading: 100%;
}
.add-item {
  align-self: flex-start;
  margin-inline: 24px;
  color: var(--muted);
}
.title,
.tags {
  margin: 0 24px;
  background: none;
  border: 0;
}
.title {
  margin-top: 28px;
  font: 600 27px/1.3 var(--display);
}
.tags {
  padding: 2px 0 4px;
  color: var(--muted);
  font-size: 13px;
}
.tags input {
  background: none;
  color: var(--ink);
  border: 0;
  padding: 4px;
}
input::placeholder {
  color: var(--muted);
}
.deleted {
  padding: 24px;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
.leave {
  padding: 4px 12px;
  font-size: 12px;
  visibility: hidden;
}
.source:focus-within + .add-item + .leave {
  visibility: visible;
}
.deleted h2 {
  margin-bottom: 16px;
}
article > :deep(.remind) {
  padding: 8px 24px;
  flex-shrink: 0;
}
article > :deep(.remind > .btn) {
  border-radius: 100px;
  background: var(--warn-tint);
  color: var(--warn);
}
article > :deep(.source) {
  min-height: 128px;
  width: min(100%, 708px);
  flex: 1;
}
article:has(.linked) > :deep(.source) {
  min-height: 160px;
}
</style>
