<script setup lang="ts">
import { computed, inject } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import DropMenu from '@/components/work/DropMenu.vue';
import SendTo from '@/components/work/SendTo.vue';
import StudioHeader from '@/components/work/StudioHeader.vue';
import ToolButton from '@/components/work/ToolButton.vue';
import ToolGroup from '@/components/work/ToolGroup.vue';
import ToolRow from '@/components/work/ToolRow.vue';
import { editorKey, openPdfTool } from '@/lib/editor';
import { needsChoice } from '@/lib/search';
import { combo, hint, label } from '@/lib/shortcuts';
import { changePdfTask, modeSetters, openTool } from '@/lib/store';
import { toolById } from '@/lib/tools';
import { findTools, menus, shortcuts } from './pdfMenus';

const props = defineProps<{
  rail: boolean;
  inspector: boolean;
  task?: boolean;
  reader: boolean;
  privateOpen: boolean;
}>();
const emit = defineEmits<{
  toggleRail: [];
  toggleInspector: [];
  toggleReader: [];
  notes: [];
  replace: [];
  save: [];
  print: [];
  find: [];
}>();
const ed = inject(editorKey)!;
const tab = ed.tab;
const tasks = computed(shortcuts);
const modes = computed(() =>
  (
    [
      ['edit-pdf', 'Edit'],
      ['annotate', 'Comment'],
      ['fill-form', 'Fill & Sign'],
      ['organise', 'Organise pages'],
      ['redact', 'Redact'],
      ['view-pdf', 'Read'],
    ] as const
  ).flatMap(([id, name], i) => {
    const tool = toolById(id);
    return tool?.view === 'document' ? [{ id, name, mode: tool.mode, icon: tool.icon, rank: i + 1 }] : [];
  }),
);
function run(id: string) {
  const tool = toolById(id);
  if (!tool) return;
  if (tool.view === 'document') {
    const set = () => modeSetters.get(tab.id)?.(tool.mode);
    if (props.task) changePdfTask(tab.id, undefined, set);
    else void set();
  } else if (tool.kinds.includes('pdf')) void openPdfTool(ed, id);
  else openTool(id);
}
function activeTask(id: string) {
  const task = tab.task?.tool;
  if (!task) return false;
  if (id === 'split') return task === 'split' || task === 'extract';
  if (id === 'merge') return task === 'merge' || task === 'interleave';
  return task === id || (id === 'convert-pdf' && toolById(task)?.pdf?.[2] === 'Convert');
}
const canCompare = computed(() => tab.session.undo && tab.session.samePages);
function compare() {
  ed.comparing.value = ed.comparing.value === null ? 0.5 : null;
}
const saveLabel = computed(() => (props.task ? 'Save draft copy' : 'Save copy'));
const entries = computed(() =>
  menus(run, {
    save: { label: saveLabel.value, icon: 'save', run: () => emit('save'), keys: label(combo('save')) },
    print: { label: 'Print', icon: 'print', run: () => emit('print'), keys: label(combo('print')) },
    undo: {
      label: 'Undo',
      icon: 'undo',
      run: () => ed.step('undo'),
      disabled: !tab.session.undo || ed.busy.value,
      keys: label(combo('undo')),
    },
    redo: {
      label: 'Redo',
      icon: 'redo',
      run: () => ed.step('redo'),
      disabled: !tab.session.redo || ed.busy.value,
      keys: label(combo('redo')),
    },
    find: { label: 'Find in document', icon: 'search', run: () => emit('find'), keys: label(combo('find')) },
    view: {
      label: 'View settings',
      icon: 'settings',
      items: [
        { label: 'Pages and bookmarks', icon: 'sidebar', checked: props.rail, run: () => emit('toggleRail') },
        { label: 'Inspector', icon: 'info', checked: props.inspector, run: () => emit('toggleInspector') },
        { label: 'Read aloud and reading tools', icon: 'speaker', checked: props.reader, run: () => emit('toggleReader') },
        {
          label: 'Compare with the original',
          icon: 'compare',
          checked: ed.comparing.value !== null,
          disabled: !canCompare.value,
          run: compare,
        },
      ],
    },
    home: { label: 'Return to PDF Studio', icon: 'left', divide: true, run: () => openTool('pdf-studio', [], { start: true }) },
  }),
);
</script>
<template>
  <StudioHeader
    kind="pdf"
    :name="tab.title"
    :state="tab.session.dirty || ed.pending.value ? 'Unsaved changes' : 'Original unchanged'"
    :menus="entries"
    :find-tools="findTools"
    :needs-choice="needsChoice"
  >
    <template #actions>
      <button type="button" class="btn" :title="hint('print')" @click="emit('print')">
        <AppIcon name="print" :size="18" />Print
      </button>
      <div class="save">
        <button type="button" class="btn primary" :title="hint('save')" @click="emit('save')">
          <AppIcon name="save" :size="18" />{{ saveLabel }}
        </button>
        <DropMenu
          label="More save options"
          :items="[
            { label: saveLabel + '…', icon: 'save', run: () => emit('save') },
            {
              label: 'Replace original…',
              icon: 'warning',
              disabled: !!task || !ed.pending.value || ed.info.value.signed,
              run: () => emit('replace'),
            },
          ]"
        />
      </div>
    </template>
    <template #toolbar>
      <ToolRow class="strip" aria-label="PDF tools">
        <ToolGroup :line="false">
          <ToolButton name="Show pages and bookmarks" icon="sidebar" :on="rail" @click="emit('toggleRail')" />
          <ToolButton
            name="Undo"
            icon="undo"
            :hint="hint('undo')"
            :disabled="!tab.session.undo || ed.busy.value"
            @click="ed.step('undo')"
          />
          <ToolButton
            name="Redo"
            icon="redo"
            :hint="hint('redo')"
            :disabled="!tab.session.redo || ed.busy.value"
            @click="ed.step('redo')"
          />
        </ToolGroup>
        <ToolGroup>
          <ToolButton
            v-for="tool in tasks"
            :key="tool.id"
            :name="tool.label"
            :icon="tool.icon"
            :on="activeTask(tool.id)"
            @click="run(tool.id)"
            >{{ tool.label }}</ToolButton
          >
        </ToolGroup>
        <ToolGroup v-for="(tool, i) of modes" :key="tool.id" :line="!i" :rank="tool.rank">
          <ToolButton
            :class="{ redact: tool.mode === 'redact' }"
            :name="tool.name"
            :icon="tool.icon"
            :on="!task && ed.mode.value === tool.mode"
            @click="run(tool.id)"
            >{{ tool.name }}</ToolButton
          >
          <ToolButton
            v-if="tool.mode === 'edit' && (ed.mode.value === 'edit' || ed.mode.value === 'add') && toolById('add-content')"
            name="Add"
            icon="text"
            :on="!task && ed.mode.value === 'add'"
            hint="Add text or pictures"
            @click="run('add-content')"
            >Add</ToolButton
          >
        </ToolGroup>
        <span class="grow" />
        <ToolGroup v-if="ed.mode.value === 'view' && !task" :rank="8" :line="false">
          <ToolButton name="Add note" icon="book" :on="privateOpen" @click="emit('notes')" />
          <SendTo
            v-if="!privateOpen && tab.session.info.type === 'pdf'"
            note-shortcut
            :file="tab.file"
            :session="tab.session"
            :page="(ed.selected.value?.page ?? ed.current.value) + 1"
            :quote="ed.selected.value?.text"
          />
        </ToolGroup>
        <slot />
        <ToolGroup :rank="7" :line="false">
          <ToolButton
            name="Compare with the original"
            icon="compare"
            :on="ed.comparing.value !== null"
            :disabled="!canCompare"
            :hint="
              tab.session.samePages ? undefined : 'Pages were moved, added or removed, so they can’t be laid over the original'
            "
            @click="compare"
          />
          <ToolButton name="Read aloud and reading tools" icon="speaker" :on="reader" @click="emit('toggleReader')" />
          <ToolButton name="Inspector" icon="info" :on="inspector" @click="emit('toggleInspector')" />
        </ToolGroup>
        <ToolButton name="Find in document" icon="search" :hint="hint('find')" @click="emit('find')" />
      </ToolRow>
    </template>
  </StudioHeader>
</template>
<style scoped>
.save {
  display: flex;
  align-items: center;
  gap: 1px;
}
.save > .primary {
  border-top-right-radius: 0;
  border-bottom-right-radius: 0;
}
.save :deep(.drop) {
  border-top-left-radius: 0;
  border-bottom-left-radius: 0;
  background: var(--action);
  color: var(--on-action);
  padding-inline: var(--gap-2);
}
.save :deep(.drop:hover),
.save :deep(.drop[aria-expanded='true']) {
  background: var(--action-hover);
  color: var(--on-action);
}
.strip :deep(.tool) {
  white-space: nowrap;
  gap: var(--gap-1);
  font-size: var(--text);
}
.strip :deep(.tool.redact[aria-pressed='true']) {
  background: var(--redact);
  color: #fff;
}
</style>
