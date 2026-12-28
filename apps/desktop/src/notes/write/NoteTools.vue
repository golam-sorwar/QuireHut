<script setup lang="ts">
import { computed, useTemplateRef } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import type { MenuEntry } from '@/components/work/action';
import type { Desk } from '@/lib/markdown/desk';
import AppIcon from '@/components/AppIcon.vue';
import DropMenu from '@/components/work/DropMenu.vue';
import SendTo from '@/components/work/SendTo.vue';
import ToolButton from '@/components/work/ToolButton.vue';
import ToolGroup from '@/components/work/ToolGroup.vue';
import ToolRow from '@/components/work/ToolRow.vue';
import type { Look } from '@/lib/markdown/inline';
import { nameOf } from '../notebook';
import { noteTable } from '../sheet';
import type { Writing } from './writing';
/** The tools above the open note. */
const props = defineProps<{
  region: 'menu' | 'list' | 'editor';
  note?: NoteFile;
  deleted?: NoteFile;
  desk?: Desk;
  writing: Writing;
  dirty: boolean;
  saving: boolean;
}>();
const emit = defineEmits<{
  back: [];
  place: [];
  picture: [];
  remind: [];
  organize: [];
  pin: [];
  remove: [];
  restore: [];
  save: [];
}>();
const { preview, field, format, look, checklist, insertTable, switchMode } = props.writing;
const headings = computed<MenuEntry[]>(() => [
  ...[1, 2, 3].map((level) => ({ label: 'Heading ' + level, run: () => format({ do: 'heading', level }) })),
  { label: 'Plain text', divide: true, run: () => format({ do: 'heading', level: 0 }) },
]);
/** Whether the words at the cursor look like this. The source does not say it. */
const on = (look: Look) => field.value?.looks?.has(look);
const mode = useTemplateRef<HTMLButtonElement>('mode');
defineExpose({ focus: () => mode.value?.focus() });
</script>
<template>
  <ToolRow>
    <button
      v-if="region !== 'menu'"
      type="button"
      class="btn quiet back"
      :aria-label="region === 'editor' ? 'Back to note list' : 'Back to folders and tags'"
      @click="emit('back')"
    >
      <AppIcon name="left" :size="18" />Back
    </button>
    <template v-if="note">
      <ToolGroup :line="false">
        <ToolButton name="Undo" icon="undo" combo="Mod+Z" :disabled="!desk?.undoable.value" @click="desk?.undo()" />
        <ToolButton name="Redo" icon="redo" combo="Mod+Shift+Z" :disabled="!desk?.redoable.value" @click="desk?.redo()" />
      </ToolGroup>
      <template v-if="!preview">
        <ToolGroup :rank="1">
          <DropMenu label="Heading" icon="heading" :items="headings" />
          <ToolButton name="Bold" icon="bold" combo="Mod+B" :on="on('strong')" @click="format({ do: 'strong' })" />
          <ToolButton name="Italic" icon="italic" combo="Mod+I" :on="on('em')" @click="format({ do: 'emphasis' })" />
          <ToolButton
            name="Strike through"
            icon="strike"
            combo="Mod+Shift+X"
            :on="on('strike')"
            @click="format({ do: 'strike' })"
          />
        </ToolGroup>
        <!-- These are also above chosen words, so they are the first to fold. -->
        <ToolGroup :rank="5" :line="false">
          <ToolButton name="Underline" icon="underline" combo="Mod+U" :on="on('under')" @click="look('under')" />
          <ToolButton name="Highlight" icon="highlight" combo="Mod+Shift+H" :on="on('mark')" @click="look('mark')" />
        </ToolGroup>
        <ToolGroup :rank="2">
          <ToolButton name="Bullet list" icon="bullets" @click="format({ do: 'bullets' })" />
          <ToolButton name="Numbered list" icon="numbers" @click="format({ do: 'numbers' })" />
          <ToolButton name="Checklist" icon="checklist" @click="checklist" />
        </ToolGroup>
        <ToolGroup :rank="3">
          <ToolButton name="Link a place" icon="link" :disabled="note.links.length >= 100" @click="emit('place')" />
          <ToolButton name="Insert picture" icon="image" @click="emit('picture')" />
          <ToolButton name="Insert table" icon="table" @click="insertTable" />
          <ToolButton name="Code" icon="code" combo="Mod+E" :on="on('code')" @click="format({ do: 'code' })" />
        </ToolGroup>
      </template>
      <ToolGroup>
        <ToolButton name="Remind me" icon="bell" :disabled="!note.id && !note.title && !dirty" @click="emit('remind')" />
        <SendTo
          v-if="desk"
          :title="nameOf(note)"
          :markdown="() => desk?.lines.all() ?? ''"
          :find-table="() => desk && noteTable(desk.lines, desk.selection.value.start, nameOf(note!))"
        />
      </ToolGroup>
      <div class="grow" />
      <ToolGroup :rank="4" :line="false">
        <ToolButton name="Organize note" icon="folder" @click="emit('organize')" />
        <ToolButton :name="note.pinned ? 'Unpin note' : 'Pin note'" icon="pin" :on="note.pinned" @click="emit('pin')" />
        <ToolButton
          name="Delete note"
          hint="Move to Deleted"
          icon="trash"
          :disabled="!note.id && !dirty"
          @click="emit('remove')"
        />
      </ToolGroup>
      <button class="btn quiet" title="Save now" :disabled="saving || !dirty" @click="emit('save')">
        <AppIcon name="save" :size="18" />Save
      </button>
      <button
        ref="mode"
        class="btn quiet"
        :aria-label="preview ? 'Edit' : 'Preview'"
        :title="preview ? 'Go on writing' : 'See the finished note'"
        :aria-pressed="preview"
        @click="switchMode"
      >
        <AppIcon :name="preview ? 'pen' : 'page'" :size="18" /><span>{{ preview ? 'Edit' : 'Preview' }}</span>
      </button>
    </template>
    <template v-else-if="deleted"
      ><span class="grow">Deleted · Read only</span
      ><button class="btn" @click="emit('restore')"><AppIcon name="undo" />Restore</button></template
    >
    <span v-else class="hint muted">Choose a note or start a new one.</span>
  </ToolRow>
</template>
<style scoped>
.back {
  display: none;
}
@container (max-width:960px) {
  .back {
    display: inline-flex;
  }
}
</style>
