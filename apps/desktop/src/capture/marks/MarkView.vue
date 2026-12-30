<script setup lang="ts">
/** Quick standalone marking view for a captured still take. */
import { computed, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { mediaUrl } from '@/lib/clip';
import MarkLayer from './MarkLayer.vue';
import MarkOptions from './MarkOptions.vue';
import {
  DEFAULT_MARK_COLOUR,
  DEFAULT_MARK_WIDTH,
  clearMarks,
  createMarkHistory,
  hasMarks,
  parseMarks,
  removeMarkAt,
  serialiseMarks,
  setHideMode,
  updateLabel,
  type MarkHide,
  type MarkHideMode,
  type MarkLabel,
  type MarkSelection,
  type MarkShape,
  type MarkState,
  type MarkTool,
} from './marks';

const props = withDefaults(
  defineProps<{
    take: string;
    initialMarks?: string | null;
    saveMarks?: (take: string, json: string) => Promise<void> | void;
    title?: string;
  }>(),
  {
    initialMarks: null,
    saveMarks: undefined,
    title: 'Mark up',
  },
);

const emit = defineEmits<{
  save: [take: string, json: string];
  close: [];
}>();

function isSafeTake(value: string): boolean {
  return value.length > 0 && value.length <= 200 && !value.includes('/') && !value.includes('\\') && !value.includes('..');
}

// Edit against the full-resolution original so saved marks do not obscure what sits beneath them.
const previewSrc = computed(() => (isSafeTake(props.take) ? mediaUrl(`take/${props.take}/original`) : ''));

const history = createMarkHistory(parseMarks(props.initialMarks));
const state = ref<MarkState>(history.current());
const canUndo = ref(history.canUndo());
const canRedo = ref(history.canRedo());
const dirty = ref(false);
const saving = ref(false);
const confirmingClose = ref(false);
const statusText = ref('');
const errorText = ref('');

const tool = ref<MarkTool>('arrow');
const colour = ref(DEFAULT_MARK_COLOUR);
const width = ref(DEFAULT_MARK_WIDTH);
const fill = ref(false);
const opacity = ref(1);
const selected = ref<MarkSelection>(null);

const imageWidth = ref(0);
const imageHeight = ref(0);
const imageLoaded = ref(false);

function syncHistoryFlags() {
  canUndo.value = history.canUndo();
  canRedo.value = history.canRedo();
}

watch(
  () => [props.take, props.initialMarks] as const,
  ([, raw]) => {
    const fresh = history.reset(parseMarks(raw));
    state.value = fresh;
    selected.value = null;
    dirty.value = false;
    confirmingClose.value = false;
    statusText.value = '';
    errorText.value = '';
    syncHistoryFlags();
  },
);

const selectedLabel = computed<MarkLabel | null>(() =>
  selected.value?.kind === 'label' ? (state.value.labels[selected.value.index] ?? null) : null,
);

const anyMarks = computed(() => hasMarks(state.value));

function applyState(next: MarkState) {
  state.value = history.push(next);
  dirty.value = true;
  statusText.value = '';
  errorText.value = '';
  syncHistoryFlags();
}

function onUpdateShapes(shapes: MarkShape[]) {
  applyState({ ...state.value, shapes });
}

function onUpdateLabels(labels: MarkLabel[]) {
  applyState({ ...state.value, labels });
}

function onUpdateHide(hide: MarkHide) {
  applyState({ ...state.value, hide });
}

function onHideMode(mode: MarkHideMode) {
  applyState(setHideMode(state.value, mode));
}

function onSelectedLabelText(event: Event) {
  if (selected.value?.kind !== 'label') return;
  const text = (event.target as HTMLTextAreaElement).value;
  applyState(updateLabel(state.value, selected.value.index, { text }));
}

function undo() {
  const prev = history.undo();
  if (!prev) return;
  state.value = prev;
  selected.value = null;
  dirty.value = true;
  statusText.value = '';
  errorText.value = '';
  syncHistoryFlags();
}

function redo() {
  const next = history.redo();
  if (!next) return;
  state.value = next;
  selected.value = null;
  dirty.value = true;
  statusText.value = '';
  errorText.value = '';
  syncHistoryFlags();
}

function removeSelected() {
  if (!selected.value) return;
  applyState(removeMarkAt(state.value, selected.value));
  selected.value = null;
}

function clearAll() {
  if (!anyMarks.value) return;
  applyState(clearMarks(state.value));
  selected.value = null;
}

function onImageLoad(event: Event) {
  const img = event.target as HTMLImageElement;
  if (img.naturalWidth > 0 && img.naturalHeight > 0) {
    imageWidth.value = img.naturalWidth;
    imageHeight.value = img.naturalHeight;
    imageLoaded.value = true;
  }
}

async function save() {
  if (saving.value) return;
  if (!imageLoaded.value || imageWidth.value <= 0 || imageHeight.value <= 0) {
    errorText.value = 'Wait for the full picture to load before saving marks.';
    return;
  }
  const json = serialiseMarks(state.value, imageWidth.value, imageHeight.value);
  saving.value = true;
  errorText.value = '';
  try {
    if (props.saveMarks) await props.saveMarks(props.take, json);
    emit('save', props.take, json);
    dirty.value = false;
    confirmingClose.value = false;
    statusText.value = 'Saved';
  } catch {
    statusText.value = '';
    errorText.value = 'Could not save marks. Try again.';
  } finally {
    saving.value = false;
  }
}

function requestClose() {
  if (saving.value) return;
  if (dirty.value) {
    confirmingClose.value = true;
    return;
  }
  emit('close');
}

function forceClose() {
  confirmingClose.value = false;
  emit('close');
}

function close() {
  requestClose();
}

defineExpose({ requestClose });

function onKeydown(event: KeyboardEvent) {
  const target = event.target as HTMLElement | null;
  const typing = !!target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.isContentEditable);

  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 's') {
    event.preventDefault();
    void save();
    return;
  }
  if (!typing && (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'z') {
    event.preventDefault();
    if (event.shiftKey) redo();
    else undo();
    return;
  }
  if (!typing && (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'y') {
    event.preventDefault();
    redo();
    return;
  }
  if (event.key === 'Escape' && !typing) {
    event.preventDefault();
    close();
  }
}
</script>

<template>
  <section class="mark-view" :aria-label="title" @keydown="onKeydown">
    <header class="bar">
      <h2>{{ title }}</h2>
      <span v-if="errorText" class="status bad" role="alert">{{ errorText }}</span>
      <span v-else-if="statusText" class="status ok" role="status">{{ statusText }}</span>
      <span v-else-if="dirty" class="status muted">Unsaved changes</span>
      <div class="bar-actions">
        <button type="button" class="btn" :disabled="!canUndo || saving" aria-label="Undo" @click="undo">
          <AppIcon name="undo" :size="16" />Undo
        </button>
        <button type="button" class="btn" :disabled="!canRedo || saving" aria-label="Redo" @click="redo">
          <AppIcon name="redo" :size="16" />Redo
        </button>
        <button type="button" class="btn primary" :disabled="saving" aria-label="Save marks" @click="save">
          <AppIcon name="save" :size="16" />{{ saving ? 'Saving…' : 'Save' }}
        </button>
        <button type="button" class="btn" aria-label="Close" @click="close"><AppIcon name="close" :size="16" />Close</button>
      </div>
    </header>

    <div v-if="confirmingClose" class="confirm-bar" role="alertdialog" aria-label="Unsaved mark changes">
      <span>You have unsaved changes. Close without saving?</span>
      <div class="bar-actions">
        <button type="button" class="btn" autofocus @click="confirmingClose = false">Keep editing</button>
        <button type="button" class="btn danger" @click="forceClose">Close without saving</button>
      </div>
    </div>

    <div class="body">
      <div class="stage">
        <div v-if="previewSrc" class="frame">
          <img :src="previewSrc" :alt="title" @load="onImageLoad" />
          <MarkLayer
            :shapes="state.shapes"
            :labels="state.labels"
            :hide="state.hide"
            :tool="tool"
            :colour="colour"
            :width="width"
            :fill="fill"
            :opacity="opacity"
            :selected="selected"
            :image-width="imageWidth"
            :image-height="imageHeight"
            :disabled="saving"
            @update:shapes="onUpdateShapes"
            @update:labels="onUpdateLabels"
            @update:hide="onUpdateHide"
            @update:selected="selected = $event"
          />
        </div>
        <p v-else class="muted" role="alert">This capture preview is not available.</p>
      </div>

      <aside class="side">
        <MarkOptions
          :tool="tool"
          :colour="colour"
          :width="width"
          :fill="fill"
          :opacity="opacity"
          :hide-mode="state.hide.mode"
          :can-undo="canUndo"
          :can-redo="canRedo"
          :has-selection="selected !== null"
          :has-marks="anyMarks"
          :disabled="saving"
          :show-history="false"
          @update:tool="tool = $event"
          @update:colour="colour = $event"
          @update:width="width = $event"
          @update:fill="fill = $event"
          @update:opacity="opacity = $event"
          @update:hide-mode="onHideMode"
          @undo="undo"
          @redo="redo"
          @remove="removeSelected"
          @clear="clearAll"
        />

        <label v-if="selectedLabel" class="label-edit">
          <span class="label">Text</span>
          <textarea
            class="input"
            rows="2"
            aria-label="Selected label text"
            :value="selectedLabel.text"
            @input="onSelectedLabelText"
          />
        </label>
      </aside>
    </div>
  </section>
</template>

<style scoped>
.mark-view {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
  min-width: 0;
  width: 100%;
  height: 100%;
  background: var(--canvas);
  color: var(--ink);
  border: 1px solid var(--line);
  border-radius: var(--r-m, 8px);
  overflow: hidden;
}
.bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--gap-3, 12px);
  padding: 10px 14px;
  border-bottom: 1px solid var(--line);
  background: var(--panel);
}
.confirm-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 8px 14px;
  border-bottom: 1px solid var(--line);
  background: var(--warn-tint);
  color: var(--ink);
  font-size: var(--text-s, 12px);
}
.bar h2 {
  font-size: var(--text-l, 16px);
  font-weight: 600;
  margin-right: auto;
}
.status {
  font-size: var(--text-s, 12px);
}
.status.bad {
  color: var(--danger);
}
.status.ok {
  color: var(--tint-ink);
}
.bar-actions {
  display: flex;
  align-items: center;
  gap: 6px;
}
.body {
  display: grid;
  flex: 1;
  grid-template-columns: minmax(0, 1fr) 256px;
  min-height: 0;
  min-width: 0;
  overflow: hidden;
}
.stage {
  display: flex;
  align-items: center;
  justify-content: center;
  min-width: 0;
  min-height: 0;
  padding: 12px;
  background: var(--stage);
  overflow: hidden;
}
.frame {
  position: relative;
  display: inline-block;
  line-height: 0;
  max-width: 100%;
  max-height: 100%;
  box-shadow: var(--shadow-2);
  background: var(--panel);
}
.frame img {
  display: block;
  max-width: 100%;
  max-height: calc(100vh - 210px);
  width: auto;
  height: auto;
  user-select: none;
  pointer-events: none;
}
.side {
  display: grid;
  align-content: start;
  gap: var(--gap-3, 12px);
  min-width: 0;
  padding: 12px;
  border-left: 1px solid var(--line);
  background: var(--panel);
  overflow-y: auto;
  overflow-x: hidden;
}
.label-edit {
  display: grid;
  gap: 6px;
  padding-top: 8px;
  border-top: 1px solid var(--line);
}
@media (max-width: 760px) {
  .body {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr) auto;
  }
  .side {
    border-left: 0;
    border-top: 1px solid var(--line);
  }
}
</style>
