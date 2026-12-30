<script setup lang="ts">
import { computed, ref, shallowRef, useTemplateRef } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import AppIcon from '@/components/AppIcon.vue';
import EmptyScreen from '@/components/work/EmptyScreen.vue';
import NoticeLine from '@/components/work/NoticeLine.vue';
import type { WorkAction } from '@/components/work/action';
import InsertMenu from '@/components/work/InsertMenu.vue';
import { label, pressed } from '@/lib/shortcuts';
import type { Leaf } from '@/lib/markdown/inline';
import SourceEditor from '@/markdown/SourceEditor.vue';
import NoteLinks from '../links/NoteLinks.vue';
import NotePreview from '../NotePreview.vue';
import NoteReminder from '../reminders/NoteReminder.vue';
import { nameOf, type useDraft } from '../notebook';
import FinishedText from './FinishedText.vue';
import LineHandle from './LineHandle.vue';
import { useInsertMenu } from './insertMenu';
import { relative } from '../links/references';
import { figure } from '../pictures';
import PictureTools from './PictureTools.vue';
import { useSeenPictures } from './seen';
import SelectionTools from './SelectionTools.vue';
import type { Writing } from './writing';
/** The open note: its title, its tags, the text and what it is linked with. */
const props = defineProps<{
  draft: ReturnType<typeof useDraft>;
  writing: Writing;
  notes: NoteFile[];
  deleted?: NoteFile;
  busy: boolean;
}>();
const emit = defineEmits<{
  open: [id: string];
  follow: [address: string, wiki: boolean];
  backlinks: [];
  leave: [];
  /** Asks for the words of a linked file. */
  text: [handle: string];
  picture: [];
  file: [];
  place: [];
  remind: [];
  due: [ids: string[]];
  done: [ids: string[]];
  /** The title is written to its end. */
  renamed: [];
}>();
const templateHint = 'Use {{date}}, {{time}} or {{title}} in the text. New notes fill these in and reopen checked items.';
const { note, desk, change, save, copied, failure, tags, setTags } = props.draft;
const {
  preview,
  source: raw,
  field,
  focus,
  pasteError,
  paste,
  addItem,
  switchMode,
  format,
  checklist,
  tick,
  ticked,
  insertTable,
  insertBlock,
  drawing,
} = props.writing;
const links = ref<InstanceType<typeof NoteLinks> | null>(null);
const reminder = ref<InstanceType<typeof NoteReminder> | null>(null);
const source = (el: unknown) => (field.value = el as InstanceType<typeof SourceEditor> | null);
const finished = shallowRef<InstanceType<typeof FinishedText> | null>(null);
const page = (el: unknown) => (field.value = finished.value = el as InstanceType<typeof FinishedText> | null);
const pictures = computed(() => (desk.value ? figure() : undefined));
useSeenPictures(
  () => desk.value,
  () => desk.value?.lines.all(),
);

// ---- what "/" and "[[" offer ----
const offers = (): WorkAction[] => [
  ...[1, 2, 3].map((level): WorkAction => ({
    label: 'Heading ' + level,
    icon: 'heading',
    run: () => format({ do: 'heading', level }),
  })),
  { label: 'Bullet list', icon: 'bullets', run: () => format({ do: 'bullets' }) },
  { label: 'Numbered list', icon: 'numbers', run: () => format({ do: 'numbers' }) },
  { label: 'Checklist', icon: 'checklist', run: checklist },
  { label: 'Table', icon: 'table', run: insertTable },
  { label: 'Picture', icon: 'image', run: () => emit('picture') },
  { label: 'File', icon: 'doc', run: () => emit('file') },
  { label: 'Drawing', icon: 'pen', run: () => (drawing.value = true) },
  { label: 'Code', icon: 'code', run: () => insertBlock('```\n\n```', 4) },
  { label: 'Line across the page', icon: 'minus', run: () => insertBlock('---\n\n') },
  { label: 'Link a note', icon: 'note', run: () => finished.value?.put('[[') },
  { label: 'Link a place', icon: 'link', run: () => emit('place') },
  { label: 'Remind me', icon: 'bell', run: () => emit('remind') },
];
const {
  open: menu,
  query,
  list,
  pick,
  close,
} = useInsertMenu({
  field: finished,
  desk: () => desk.value,
  items: offers,
  notes: () => props.notes.filter((n) => n.id !== note.value?.id),
  linked: (n) => links.value?.pick(n),
});
const insertMenu = useTemplateRef<InstanceType<typeof InsertMenu>>('insertMenu'),
  tools = useTemplateRef<InstanceType<typeof SelectionTools>>('tools'),
  photo = useTemplateRef<InstanceType<typeof PictureTools>>('photo');
/** Opens another note. Addresses are never followed out of a notebook. */
function follow(leaf: Leaf) {
  if (leaf.to && (leaf.kind === 'note' || (leaf.kind !== 'picture' && relative(leaf.to))))
    emit('follow', leaf.to, leaf.kind === 'note');
}
const name = computed(() => (note.value ? nameOf(note.value) : props.deleted ? 'Deleted note' : 'Note'));
function key(e: KeyboardEvent) {
  if (!e.isComposing && pressed(e) === 'Mod+Enter' && tick()) e.preventDefault();
  else if (raw.value) links.value?.key(e);
  else if (menu.value && !e.isComposing && insertMenu.value?.key(e)) e.preventDefault();
  else if (e.key === 'Escape' && !e.isComposing && (close() || tools.value?.close() || photo.value?.close())) e.preventDefault();
  else if (
    (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10') || e.key === 'F6') &&
    !e.isComposing &&
    photo.value?.enter()
  ) {
    e.preventDefault();
    e.stopPropagation();
  } else if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'k' && desk.value) {
    const s = desk.value.selection.value;
    if (s.end > s.start && tools.value) {
      e.preventDefault();
      e.stopPropagation();
      tools.value.ask();
    } else if (tools.value?.linked) {
      e.preventDefault();
      e.stopPropagation();
      tools.value.enter();
    }
  }
  if (e.defaultPrevented) return;
  if (e.key === 'Escape' && !e.isComposing && !desk.value?.extras.value.length) {
    e.preventDefault();
    emit('leave');
  }
}
/** Said to screen readers too, which don't notice that tools appeared beside the cursor. */
const nearby = computed(() =>
  photo.value?.there
    ? ` Press ${label('Shift+F10')} for the tools of this picture.`
    : tools.value?.linked
      ? ` Press ${label('Mod+K')} for the tools of this link.`
      : '',
);
defineExpose({ reminder, photo });
</script>
<template>
  <article :inert="busy" :aria-label="name" data-scroll :class="{ raw }">
    <span class="sr" role="status">{{ ticked }}</span>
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
        :action="{ label: 'Save as new note', run: () => void save(true).then(focus) }"
      />
      <NoticeLine
        v-if="pasteError"
        tone="check"
        :message="pasteError"
        :action="{ label: 'Dismiss', run: () => (pasteError = '') }"
      />
      <input
        class="title"
        :value="note.title"
        aria-label="Title"
        placeholder="Untitled"
        maxlength="240"
        @input="change({ title: ($event.target as HTMLInputElement).value })"
        @change="emit('renamed')"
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
      <p v-if="note.tags.includes('template') || note.tags.includes('daily-template')" class="template-hint muted">
        {{ templateHint }}
      </p>
    </template>
    <NoteReminder ref="reminder" :note="note ?? null" :save="save" @due="emit('due', $event)" @done="emit('done', $event)" />
    <template v-if="note && desk">
      <NotePreview v-if="preview" :key="desk.session" :desk="desk" @edit="switchMode" />
      <template v-else-if="!raw">
        <FinishedText
          :ref="page"
          :key="desk.session"
          :desk="desk"
          :picture="pictures!"
          @pasted="paste"
          @key="key"
          @follow="follow"
          @full="photo?.look()"
        />
        <LineHandle v-if="finished" :key="desk.session" :field="finished" />
        <SelectionTools
          v-if="finished"
          ref="tools"
          :field="finished"
          :selection="desk.selection.value"
          :off="!!menu || !!photo?.there"
          @follow="follow"
        />
        <PictureTools
          v-if="finished"
          ref="photo"
          :field="finished"
          :selection="desk.selection.value"
          :off="!!menu"
          :locked="desk.locked"
        />
        <InsertMenu v-if="menu" ref="insertMenu" :items="list" :query="query" :place="menu.place" @pick="pick" />
      </template>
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
      <div class="row add-item">
        <button type="button" class="btn quiet" @click="addItem"><AppIcon name="plus" :size="16" />Add an item</button>
        <button
          v-if="note.id && notes.length > 1"
          type="button"
          class="btn quiet"
          aria-label="Backlinks and mentions"
          @click="emit('backlinks')"
        >
          <AppIcon name="link" :size="16" />Backlinks and mentions
        </button>
      </div>
      <p v-if="!preview" class="leave muted">
        Press Esc to return to the note controls.<span role="status">{{ nearby }}</span>
      </p>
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
      :quiet="!raw"
      @open="emit('open', $event)"
      @focus="focus()"
      @links="change({ links: $event })"
      @text="emit('text', $event)"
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
  flex-wrap: wrap;
  margin-inline: 24px;
  color: var(--muted);
}
.template-hint {
  margin-inline: 24px;
  font-size: 12px;
}
.title,
.tags {
  margin: 0 24px;
  background: none;
  border: 0;
}
.title {
  margin-top: 24px;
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
.source:focus-within + .add-item + .leave,
.finished:focus + .add-item + .leave {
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
article > :deep(.finished) {
  flex: 1 0 auto;
  min-height: 160px;
  margin: 8px 24px 0;
  font-size: 14px;
  line-height: 1.65;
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
