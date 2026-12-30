<script setup lang="ts">
/** Export choices panel for Studio recordings with lossless copy first, progress tracking and post-export actions. */
import { computed, useId } from 'vue';
import { bytes } from '@/lib/format';
import {
  EXPORT_CHOICES,
  EXPORT_QUALITIES,
  canStartExport,
  describeExportError,
  estimateExportBytes,
  formatEta,
  type ExportChoice,
  type ExportErrorCode,
  type ExportOptions,
  type ExportQuality,
} from './export';

const props = withDefaults(
  defineProps<{
    durationMs: number;
    width: number;
    height: number;
    sourceBytes?: number;
    modelValue: ExportOptions;
    /** Progress fraction from 0 to 1. */
    progress?: number;
    etaMs?: number;
    exporting?: boolean;
    done?: boolean;
    error?: ExportErrorCode;
  }>(),
  {
    sourceBytes: undefined,
    progress: 0,
    etaMs: undefined,
    exporting: false,
    done: false,
    error: undefined,
  },
);

const emit = defineEmits<{
  'update:modelValue': [options: ExportOptions];
  start: [];
  cancel: [];
  'show-in-folder': [];
  'copy-file': [];
  'send-to': [];
}>();

const headingId = useId();
const choiceGroupName = useId();
const qualityGroupName = useId();

const showQuality = computed(() => props.modelValue.choice !== 'copy');

const estimatedBytes = computed(() =>
  estimateExportBytes(props.durationMs, props.width, props.height, props.modelValue, props.sourceBytes),
);

const estimatedSizeText = computed(() => {
  if (props.modelValue.choice === 'copy') {
    const validSource = props.sourceBytes !== undefined && Number.isFinite(props.sourceBytes) && props.sourceBytes > 0;
    return validSource ? bytes(estimatedBytes.value) : 'Same as original';
  }
  return bytes(estimatedBytes.value);
});

const selectedChoiceLabel = computed(
  () => EXPORT_CHOICES.find((item) => item.id === props.modelValue.choice)?.label ?? 'Save without changes',
);

const canStart = computed(() => canStartExport({ exporting: props.exporting, durationMs: props.durationMs }));

const progressPct = computed(() => {
  const safe = Number.isFinite(props.progress) ? props.progress : 0;
  return Math.round(Math.min(1, Math.max(0, safe)) * 100);
});

const etaText = computed(() => (props.etaMs !== undefined ? formatEta(props.etaMs) : 'Working…'));

const errorText = computed(() => (props.error ? describeExportError(props.error) : ''));

function selectChoice(choice: ExportChoice) {
  if (props.exporting || choice === props.modelValue.choice) return;
  emit('update:modelValue', { ...props.modelValue, choice });
}

function selectQuality(quality: ExportQuality) {
  if (props.exporting || quality === props.modelValue.quality) return;
  emit('update:modelValue', { ...props.modelValue, quality });
}
</script>

<template>
  <section class="export-panel" :aria-labelledby="headingId">
    <header class="panel-header">
      <h2 :id="headingId" class="panel-title">Export</h2>
      <p class="panel-summary">Estimated file size: {{ estimatedSizeText }}</p>
    </header>

    <fieldset class="choice-group" :disabled="exporting">
      <legend class="group-legend">Format</legend>
      <div class="choice-list">
        <label
          v-for="item in EXPORT_CHOICES"
          :key="item.id"
          class="choice-option"
          :class="{ selected: modelValue.choice === item.id, disabled: exporting }"
        >
          <input
            type="radio"
            class="sr-only"
            :name="choiceGroupName"
            :value="item.id"
            :checked="modelValue.choice === item.id"
            @change="selectChoice(item.id)"
          />
          <span class="option-body">
            <span class="option-label">{{ item.label }}</span>
            <span class="option-detail">{{ item.detail }}</span>
          </span>
        </label>
      </div>
    </fieldset>

    <fieldset v-if="showQuality" class="quality-group" :disabled="exporting">
      <legend class="group-legend">Quality</legend>
      <div class="quality-list">
        <label
          v-for="item in EXPORT_QUALITIES"
          :key="item.id"
          class="quality-option"
          :class="{ selected: modelValue.quality === item.id, disabled: exporting }"
        >
          <input
            type="radio"
            class="sr-only"
            :name="qualityGroupName"
            :value="item.id"
            :checked="modelValue.quality === item.id"
            @change="selectQuality(item.id)"
          />
          <span class="quality-body">
            <span class="quality-label">{{ item.label }}</span>
            <span class="quality-detail">{{ item.detail }}</span>
          </span>
        </label>
      </div>
    </fieldset>

    <div v-if="exporting" class="status-card">
      <div class="progress-row" role="status" aria-live="polite">
        <span class="progress-label">Exporting {{ selectedChoiceLabel }}</span>
        <span class="progress-pct">{{ progressPct }}%</span>
      </div>
      <progress class="progress-bar" :value="progressPct" max="100" aria-label="Export progress" />
      <div class="progress-footer">
        <span class="eta-text" aria-live="polite">{{ etaText }}</span>
        <button type="button" class="btn btn-secondary" @click="emit('cancel')">Cancel</button>
      </div>
    </div>

    <div v-else-if="done" class="status-card done-card" role="status" aria-live="polite">
      <p class="done-text">Export complete.</p>
      <div class="action-row">
        <button type="button" class="btn btn-primary" @click="emit('show-in-folder')">Show in folder</button>
        <button type="button" class="btn btn-secondary" @click="emit('copy-file')">Copy file</button>
        <button type="button" class="btn btn-secondary" @click="emit('send-to')">Send to</button>
      </div>
    </div>

    <div v-else class="setup-footer">
      <p
        v-if="error"
        class="notice"
        :class="error === 'cancelled' ? 'notice-calm' : 'notice-error'"
        :role="error === 'cancelled' ? 'status' : 'alert'"
      >
        {{ errorText }}
      </p>
      <button type="button" class="btn btn-primary export-btn" :disabled="!canStart" @click="emit('start')">Export</button>
    </div>
  </section>
</template>

<style scoped>
.export-panel {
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
  align-items: baseline;
  justify-content: space-between;
  gap: var(--gap-3);
  flex-wrap: wrap;
}

.panel-title {
  margin: 0;
  font-size: var(--text-l);
  font-weight: 600;
  line-height: 1.3;
}

.panel-summary {
  margin: 0;
  color: var(--muted);
  font-size: var(--text-s);
}

.choice-group,
.quality-group {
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

.choice-list {
  display: flex;
  flex-direction: column;
  gap: var(--gap-2);
}

.choice-option,
.quality-option {
  display: block;
  cursor: pointer;
}

.choice-option.disabled,
.quality-option.disabled {
  cursor: default;
  opacity: 0.7;
}

.option-body,
.quality-body {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: var(--gap-2) var(--gap-3);
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--raised);
  transition:
    background-color var(--fast) var(--ease),
    border-color var(--fast) var(--ease);
}

.choice-option:not(.disabled):hover .option-body,
.quality-option:not(.disabled):hover .quality-body {
  border-color: var(--line-strong);
  background: var(--sunken);
}

.choice-option.selected .option-body,
.quality-option.selected .quality-body {
  border-color: var(--action);
  background: var(--tint);
  color: var(--tint-ink);
}

.choice-option input:focus-visible + .option-body,
.quality-option input:focus-visible + .quality-body {
  outline: 2px solid var(--focus);
  outline-offset: 2px;
}

.option-label,
.quality-label {
  font-size: var(--text-m);
  font-weight: 600;
  line-height: 1.3;
}

.option-detail,
.quality-detail {
  color: var(--muted);
  font-size: var(--text-s);
  line-height: 1.35;
}

.choice-option.selected .option-detail,
.quality-option.selected .quality-detail {
  color: var(--tint-ink);
}

.quality-list {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: var(--gap-2);
}

@media (max-width: 480px) {
  .quality-list {
    grid-template-columns: 1fr;
  }
}

.quality-body {
  height: 100%;
}

.status-card {
  display: flex;
  flex-direction: column;
  gap: var(--gap-3);
  padding: var(--gap-3);
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--sunken);
}

.done-card {
  background: var(--tint);
  border-color: var(--action);
}

.progress-row,
.progress-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--gap-3);
  flex-wrap: wrap;
}

.progress-label,
.done-text {
  margin: 0;
  font-size: var(--text);
  font-weight: 600;
}

.done-text {
  color: var(--tint-ink);
}

.progress-pct,
.eta-text {
  color: var(--muted);
  font-size: var(--text-s);
}

.progress-bar {
  width: 100%;
  height: 8px;
  border: 0;
  border-radius: 9999px;
  overflow: hidden;
  accent-color: var(--action);
  background: var(--line);
}

.progress-bar::-webkit-progress-bar {
  background: var(--line);
  border-radius: 9999px;
}

.progress-bar::-webkit-progress-value {
  background: var(--action);
  border-radius: 9999px;
  transition: width var(--slow) var(--ease);
}

.progress-bar::-moz-progress-bar {
  background: var(--action);
  border-radius: 9999px;
}

.setup-footer {
  display: flex;
  flex-direction: column;
  gap: var(--gap-3);
}

.notice {
  margin: 0;
  padding: var(--gap-2) var(--gap-3);
  border-radius: var(--r-s);
  font-size: var(--text-s);
  line-height: 1.4;
}

.notice-calm {
  border: 1px solid var(--line);
  background: var(--sunken);
  color: var(--ink);
}

.notice-error {
  border: 1px solid var(--danger);
  background: var(--danger-tint);
  color: var(--danger);
}

.action-row {
  display: flex;
  flex-wrap: wrap;
  gap: var(--gap-2);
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

.export-btn {
  width: 100%;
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
