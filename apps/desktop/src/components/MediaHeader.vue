<script setup lang="ts">
import { computed } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Tool, Values } from '@/lib/tools';
import { openTool } from '@/lib/store';
import { combo, useShortcuts } from '@/lib/shortcuts';
import { mediaHistory } from '@/lib/mediaHistory';
import { useMediaHandoff } from '@/lib/mediaHandoff';
import type { WorkAction } from './work/action';
import StudioHeader from './work/StudioHeader.vue';
import ToolRow from './work/ToolRow.vue';
import ToolButton from './work/ToolButton.vue';
import ToolGroup from './work/ToolGroup.vue';

const props = defineProps<{
  tab: string;
  gesture?: number;
  tool: Extract<Tool, { view: 'form' }>;
  current?: OpenedFile;
  files: OpenedFile[];
  locked: boolean;
}>();
const values = defineModel<Values>({ required: true });
const library = defineModel<boolean>('library', { required: true });
const focus = defineModel<boolean>('focus', { required: true });
const emit = defineEmits<{ add: []; control: [key: string] }>();
const video = computed(() => props.tool.group === 'Video Tools');
const studio = computed(() => (video.value ? 'Video Studio' : 'Audio Studio'));
const convert = computed(() => props.tool.id === 'convert-video' || props.tool.id === 'convert-audio');
const { undo, redo, canUndo, canRedo } = mediaHistory(values, () => props.gesture ?? 0);
const { edit, sendBack, checking, returning } = useMediaHandoff(props, values);
useShortcuts({ undo: () => !props.locked && undo(), redo: () => !props.locked && redo() });
const history = computed<WorkAction[]>(() => [
  { label: 'Undo', icon: 'undo', run: undo, disabled: props.locked || !canUndo.value },
  { label: 'Redo', icon: 'redo', run: redo, disabled: props.locked || !canRedo.value },
]);
const controls = computed<WorkAction[]>(() => {
  if (!convert.value) return [];
  const adjust = (key: string) => () => emit('control', key);
  const items: WorkAction[] = [
    ...(video.value ? [{ label: 'Framing', icon: 'crop' as const, run: adjust('crop') }] : []),
    { label: video.value ? 'Audio' : 'Sound', icon: 'audio', run: adjust(values.value.mute ? 'mute' : 'normalize') },
    { label: 'Speed', icon: 'sliders', run: adjust('speed') },
    { label: 'Compress', icon: 'compress', run: adjust('format') },
  ];
  return items.map((item) => ({ ...item, disabled: props.locked || (item.icon === 'audio' && values.value.format === 'gif') }));
});
const related = computed<WorkAction[]>(() => {
  const type = video.value ? 'video' : 'audio';
  const actions: [string, string, WorkAction['icon']][] = [
    ['convert-' + type, 'Edit ' + type, type],
    ['split-' + type, 'Split files', 'split'],
    ['merge-' + type, 'Join clips', 'merge'],
  ];
  if (video.value)
    actions.push(
      ['watermark-video', 'Text & logo', 'text'],
      ['video-subtitles', 'Captions', 'edit-text'],
      ['video-sound', 'Mix sound', 'speaker'],
      ['video-pictures', 'Frames', 'image'],
      ['video-background', 'Background', 'layers'],
      ['convert-audio', 'Extract audio', 'audio'],
    );
  actions.push(['repair-media', 'Repair file', 'repair']);
  return actions
    .filter(([id]) => props.tool.id !== id)
    .map(([id, label, icon]) => ({
      label,
      icon,
      run: () => openTool(id, id.startsWith('merge-') ? props.files : props.current ? [props.current] : []),
      disabled: props.current?.info?.type === 'image' && id !== 'convert-video',
    }));
});
const menus = computed(() => ({
  File: [
    {
      label: props.tool.many ? 'Import media' : 'Choose another file',
      icon: 'open' as const,
      run: () => emit('add'),
      disabled: props.locked,
    },
  ],
  Edit: [
    ...history.value,
    ...controls.value,
    ...(props.tool.id === 'convert-video' && props.files.length === 1
      ? [{ label: 'Edit in Audio Studio', icon: 'audio' as const, run: edit, disabled: props.locked }]
      : []),
    ...(returning.value
      ? [{ label: 'Apply sound to video', icon: 'video' as const, run: sendBack, disabled: props.locked || checking.value }]
      : []),
  ],
  'Open original': related.value,
  View: [
    { label: 'Project media', icon: 'folder' as const, checked: library.value, run: () => (library.value = !library.value) },
    {
      label: 'Focus mode',
      icon: 'sidebar' as const,
      disabled: props.locked,
      checked: focus.value,
      run: () => (focus.value = !focus.value),
    },
  ],
}));
</script>
<template>
  <StudioHeader
    :kind="video ? 'video' : 'audio'"
    :menus="menus"
    :name="current?.name ?? tool.name"
    :state="current ? studio + ' · Original unchanged' : studio"
  >
    <template #actions><slot name="actions" /></template>
    <template #toolbar>
      <ToolRow>
        <ToolGroup :line="false">
          <ToolButton
            v-for="a in history"
            :key="a.label"
            :name="a.label"
            :icon="a.icon!"
            :disabled="a.disabled"
            :combo="combo(a.icon === 'undo' ? 'undo' : 'redo')"
            @click="a.run"
          />
        </ToolGroup>
        <ToolGroup>
          <ToolButton
            name="Project media"
            icon="folder"
            :on="library && !focus"
            :disabled="!current"
            @click="
              library = !library || focus;
              focus = false;
            "
            >Media</ToolButton
          >
          <ToolButton name="Import media" icon="plus" :disabled="locked" @click="emit('add')" />
        </ToolGroup>
        <ToolGroup v-if="returning || (tool.id === 'convert-video' && files.length === 1)">
          <ToolButton
            v-if="returning"
            name="Apply sound to video"
            icon="video"
            :disabled="locked || checking"
            hint="Apply sound effects to the open video. Trim, cuts and speed must stay the same. Audio export settings stay here."
            @click="sendBack"
            >{{ checking ? 'Checking file…' : 'Apply sound to video' }}</ToolButton
          >
          <ToolButton
            v-else
            name="Edit in Audio Studio"
            icon="audio"
            :disabled="locked"
            hint="Open this clip in Audio Studio. Keep the timing to apply sound edits here."
            @click="edit"
            >Edit in Audio</ToolButton
          >
        </ToolGroup>
        <ToolGroup v-if="controls.length" :rank="2">
          <ToolButton
            v-for="a in controls"
            :key="a.label"
            :name="a.label"
            :icon="a.icon!"
            :disabled="a.disabled"
            @click="a.run"
            >{{ a.label }}</ToolButton
          >
        </ToolGroup>
        <ToolGroup v-for="(a, i) in related" :key="a.label" :rank="i + 3" :line="!i">
          <ToolButton
            :name="a.label"
            :hint="a.label + ' · Open original in a new tab'"
            :icon="a.icon!"
            :disabled="a.disabled"
            @click="a.run"
            >{{ a.label }}</ToolButton
          >
        </ToolGroup>
        <span class="grow" />
        <ToolButton name="Focus mode" icon="sidebar" :disabled="locked" :on="focus" @click="focus = !focus" />
      </ToolRow>
    </template>
  </StudioHeader>
</template>
