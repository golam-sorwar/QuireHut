<script setup lang="ts">
/** Camera layout, frame shape, overlay creation and tool links panel for Studio recordings. */
import { useId } from 'vue';
import {
  CAMERA_LAYOUTS,
  COVER_MODES,
  DEFAULT_COVER_MODE,
  STAGE_ASPECTS,
  type CameraLayout,
  type CoverMode,
  type OverlayKind,
  type StageAspect,
} from './stage';

const props = withDefaults(
  defineProps<{
    cameraLayout?: CameraLayout;
    aspect?: StageAspect;
    coverMode?: CoverMode;
    hasCamera?: boolean;
    disabled?: boolean;
  }>(),
  {
    cameraLayout: 'corner',
    aspect: 'original',
    coverMode: DEFAULT_COVER_MODE,
    hasCamera: true,
    disabled: false,
  },
);

const emit = defineEmits<{
  'update:cameraLayout': [layout: CameraLayout];
  'update:aspect': [aspect: StageAspect];
  'update:coverMode': [mode: CoverMode];
  'add-overlay': [payload: { kind: OverlayKind; mode?: CoverMode }];
  'import-subtitles': [];
  'open-video-tools': [];
}>();

const headingId = useId();
const cameraGroupName = useId();
const aspectGroupName = useId();
const coverModeGroupName = useId();

function selectCameraLayout(layout: CameraLayout) {
  if (props.disabled || !props.hasCamera || layout === props.cameraLayout) return;
  emit('update:cameraLayout', layout);
}

function selectAspect(aspect: StageAspect) {
  if (props.disabled || aspect === props.aspect) return;
  emit('update:aspect', aspect);
}

function selectCoverMode(mode: CoverMode) {
  if (props.disabled || mode === props.coverMode) return;
  emit('update:coverMode', mode);
}

function addCover() {
  if (props.disabled) return;
  emit('add-overlay', { kind: 'cover', mode: props.coverMode });
}

function addOverlay(kind: 'text' | 'arrow') {
  if (props.disabled) return;
  emit('add-overlay', { kind });
}
</script>

<template>
  <section class="stage-panel" :aria-labelledby="headingId">
    <header class="panel-header">
      <h2 :id="headingId" class="panel-title">Stage &amp; hiding</h2>
      <p class="panel-summary">Frame shape, camera placement and timed overlays.</p>
    </header>

    <fieldset class="option-group" :disabled="disabled || !hasCamera">
      <legend class="group-legend">Camera layout</legend>
      <div class="choice-grid">
        <label
          v-for="item in CAMERA_LAYOUTS"
          :key="item.id"
          class="choice-card"
          :class="{ selected: cameraLayout === item.id, disabled: disabled || !hasCamera }"
        >
          <input
            type="radio"
            class="sr-only"
            :name="cameraGroupName"
            :value="item.id"
            :checked="cameraLayout === item.id"
            @change="selectCameraLayout(item.id)"
          />
          <span class="choice-label">{{ item.label }}</span>
        </label>
      </div>
      <p v-if="!hasCamera" class="hint-text">No camera track in this recording.</p>
    </fieldset>

    <fieldset class="option-group" :disabled="disabled">
      <legend class="group-legend">Frame shape</legend>
      <div class="choice-grid">
        <label
          v-for="item in STAGE_ASPECTS"
          :key="item.id"
          class="choice-card"
          :class="{ selected: aspect === item.id, disabled }"
        >
          <input
            type="radio"
            class="sr-only"
            :name="aspectGroupName"
            :value="item.id"
            :checked="aspect === item.id"
            @change="selectAspect(item.id)"
          />
          <span class="choice-label">{{ item.label }}</span>
        </label>
      </div>
    </fieldset>

    <div class="section-block">
      <fieldset class="option-group" :disabled="disabled">
        <legend class="group-legend">Cover style</legend>
        <div class="cover-modes">
          <label
            v-for="item in COVER_MODES"
            :key="item.id"
            class="mode-option"
            :class="{ selected: coverMode === item.id, disabled }"
          >
            <input
              type="radio"
              class="sr-only"
              :name="coverModeGroupName"
              :value="item.id"
              :checked="coverMode === item.id"
              @change="selectCoverMode(item.id)"
            />
            <span class="mode-body">
              <span class="mode-label">{{ item.label }}</span>
              <span class="mode-detail">{{ item.detail }}</span>
            </span>
          </label>
        </div>
      </fieldset>

      <div class="overlay-actions" role="group" aria-label="Add overlay">
        <button type="button" class="btn btn-primary" :disabled="disabled" @click="addCover">Add cover</button>
        <button type="button" class="btn btn-secondary" :disabled="disabled" @click="addOverlay('text')">Add text</button>
        <button type="button" class="btn btn-secondary" :disabled="disabled" @click="addOverlay('arrow')">Add arrow</button>
      </div>
    </div>

    <div class="section-block tool-links" role="group" aria-label="More video tools">
      <button type="button" class="btn btn-secondary" :disabled="disabled" @click="emit('import-subtitles')">
        Add subtitle file
      </button>
      <button type="button" class="btn btn-secondary" :disabled="disabled" @click="emit('open-video-tools')">
        Music &amp; joining
      </button>
    </div>
  </section>
</template>

<style scoped>
.stage-panel {
  display: flex;
  flex-direction: column;
  gap: var(--gap-4);
  padding: var(--gap-4);
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  background: var(--panel);
  color: var(--ink);
  box-shadow: var(--shadow-1);
}

.panel-header {
  display: flex;
  flex-direction: column;
  gap: var(--gap-1);
}

.panel-title {
  margin: 0;
  font-size: var(--text-l);
  font-weight: 600;
  line-height: 1.3;
}

.panel-summary,
.hint-text {
  margin: 0;
  color: var(--muted);
  font-size: var(--text-s);
  line-height: 1.35;
}

.hint-text {
  margin-top: var(--gap-1);
}

.option-group {
  margin: 0;
  padding: 0;
  border: 0;
  min-width: 0;
}

.group-legend {
  margin-bottom: var(--gap-2);
  padding: 0;
  color: var(--muted);
  font-size: var(--text-s);
  font-weight: 600;
}

.choice-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--gap-2);
}

.choice-card,
.mode-option {
  display: block;
  cursor: pointer;
}

.choice-card.disabled,
.mode-option.disabled {
  cursor: default;
  opacity: 0.65;
}

.choice-label,
.mode-body {
  display: flex;
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--raised);
  transition:
    background-color var(--fast) var(--ease),
    border-color var(--fast) var(--ease);
}

.choice-label {
  align-items: center;
  justify-content: center;
  min-height: 36px;
  padding: var(--gap-1) var(--gap-2);
  font-size: var(--text);
  font-weight: 600;
  text-align: center;
}

.cover-modes {
  display: flex;
  flex-direction: column;
  gap: var(--gap-2);
}

.mode-body {
  flex-direction: column;
  gap: 2px;
  padding: var(--gap-2) var(--gap-3);
}

.mode-label {
  font-size: var(--text-m);
  font-weight: 600;
  line-height: 1.3;
}

.mode-detail {
  color: var(--muted);
  font-size: var(--text-s);
  line-height: 1.35;
}

.choice-card:not(.disabled):hover .choice-label,
.mode-option:not(.disabled):hover .mode-body {
  border-color: var(--line-strong);
  background: var(--sunken);
}

.choice-card.selected .choice-label,
.mode-option.selected .mode-body {
  border-color: var(--action);
  background: var(--tint);
  color: var(--tint-ink);
}

.mode-option.selected .mode-detail {
  color: var(--tint-ink);
}

.choice-card input:focus-visible + .choice-label,
.mode-option input:focus-visible + .mode-body {
  outline: 2px solid var(--focus);
  outline-offset: 2px;
}

.section-block {
  display: flex;
  flex-direction: column;
  gap: var(--gap-3);
}

.overlay-actions,
.tool-links {
  display: flex;
  flex-wrap: wrap;
  gap: var(--gap-2);
}

.tool-links {
  padding-top: var(--gap-3);
  border-top: 1px solid var(--line);
}

.btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-height: 34px;
  padding: 0 var(--gap-3);
  border-radius: var(--r-s);
  font: inherit;
  font-size: var(--text);
  font-weight: 600;
  cursor: pointer;
  transition:
    background-color var(--fast) var(--ease),
    border-color var(--fast) var(--ease),
    opacity var(--fast) var(--ease);
}

.btn:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: 2px;
}

.btn:disabled {
  cursor: not-allowed;
  opacity: 0.55;
}

.btn-primary {
  border: 1px solid var(--action);
  background: var(--action);
  color: var(--on-action);
}

.btn-primary:not(:disabled):hover {
  background: var(--action-hover);
  border-color: var(--action-hover);
}

.btn-secondary {
  border: 1px solid var(--line-strong);
  background: var(--raised);
  color: var(--ink);
}

.btn-secondary:not(:disabled):hover {
  background: var(--sunken);
}

.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip-path: inset(50%);
  white-space: nowrap;
  border: 0;
}
</style>
