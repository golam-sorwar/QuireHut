<script setup lang="ts">
/** Accessible step-by-step guide editor with safe previews and unbranded export. */
import { computed, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { mediaUrl } from '@/lib/clip';
import type { IconName } from '@/lib/icons';
import {
  GUIDE_EXPORT_OPTIONS,
  cloneStep,
  countUnflattenedHiddenSteps,
  exportGuideMarkdown,
  hasUnflattenedHiddenParts,
  isSafePictureHandle,
  joinSteps,
  moveStep,
  removeStep,
  updateStep,
  type GuideExportFormat,
  type GuideStepItem,
} from './guide';

const props = withDefaults(
  defineProps<{
    title?: string;
    steps: readonly GuideStepItem[];
  }>(),
  {
    title: 'Untitled guide',
  },
);

const emit = defineEmits<{
  'update:title': [title: string];
  'update:steps': [steps: GuideStepItem[]];
  'mark-step': [id: string];
  export: [format: GuideExportFormat, markdown: string];
}>();

const localTitle = ref(props.title);
const localSteps = ref<GuideStepItem[]>(props.steps.map(cloneStep));
const failedImages = ref<Record<string, boolean>>({});
const statusMessage = ref('');

watch(
  () => props.title,
  (next) => {
    localTitle.value = next;
  },
);

watch(
  () => props.steps,
  (next) => {
    const prevHandles = new Map(localSteps.value.map((step) => [step.id, step.pictureHandle]));
    const nextFailed: Record<string, boolean> = {};
    for (const step of next) {
      if (failedImages.value[step.id] && prevHandles.get(step.id) === step.pictureHandle) {
        nextFailed[step.id] = true;
      }
    }
    localSteps.value = next.map(cloneStep);
    failedImages.value = nextFailed;
  },
  { deep: true },
);

const hiddenStepCount = computed(() => countUnflattenedHiddenSteps(localSteps.value));
const hasHiddenParts = computed(() => hasUnflattenedHiddenParts(localSteps.value));
const hiddenWarningText = computed(() => {
  const n = hiddenStepCount.value;
  if (n === 0) return '';
  const lead = n === 1 ? '1 step has hidden parts' : `${n} steps have hidden parts`;
  return `${lead}. Flatten them before exporting so covered details cannot be recovered.`;
});

function previewSrc(step: GuideStepItem): string | null {
  if (failedImages.value[step.id]) return null;
  if (!isSafePictureHandle(step.pictureHandle)) return null;
  return mediaUrl(step.pictureHandle);
}

function hasUnsafeHandle(step: GuideStepItem): boolean {
  return step.pictureHandle !== null && !isSafePictureHandle(step.pictureHandle);
}

function hiddenLabel(step: GuideStepItem): string {
  const count = step.hiddenAreas?.length ?? 0;
  if (count <= 0) return '';
  return count === 1 ? '1 hidden part — flatten before export' : `${count} hidden parts — flatten before export`;
}

function exportIcon(format: GuideExportFormat): IconName {
  switch (format) {
    case 'markdown':
      return 'markdown';
    case 'pdf':
      return 'page';
    case 'word':
      return 'doc';
    case 'html':
      return 'code';
    case 'note':
      return 'note';
  }
}

function applySteps(next: GuideStepItem[]) {
  localSteps.value = next;
  statusMessage.value = '';
  emit('update:steps', next.map(cloneStep));
}

function onTitleInput(event: Event) {
  const value = (event.target as HTMLInputElement).value;
  localTitle.value = value;
  statusMessage.value = '';
  emit('update:title', value);
}

function onHeadingInput(id: string, event: Event) {
  const value = (event.target as HTMLInputElement).value;
  applySteps(updateStep(localSteps.value, id, { heading: value }));
}

function onTextInput(id: string, event: Event) {
  const value = (event.target as HTMLTextAreaElement).value;
  applySteps(updateStep(localSteps.value, id, { text: value }));
}

function onMoveUp(index: number) {
  if (index <= 0) return;
  applySteps(moveStep(localSteps.value, index, index - 1));
}

function onMoveDown(index: number) {
  if (index >= localSteps.value.length - 1) return;
  applySteps(moveStep(localSteps.value, index, index + 1));
}

function onJoinNext(index: number) {
  if (index >= localSteps.value.length - 1) return;
  applySteps(joinSteps(localSteps.value, index));
}

function onMarkStep(id: string) {
  emit('mark-step', id);
}

function onRemoveStep(id: string) {
  applySteps(removeStep(localSteps.value, id));
}

function onImageError(id: string) {
  failedImages.value = { ...failedImages.value, [id]: true };
}

function onStepKeydown(index: number, event: KeyboardEvent) {
  if (!event.altKey || event.ctrlKey || event.metaKey) return;
  if (event.key === 'ArrowUp' && index > 0) {
    event.preventDefault();
    onMoveUp(index);
  } else if (event.key === 'ArrowDown' && index < localSteps.value.length - 1) {
    event.preventDefault();
    onMoveDown(index);
  }
}

function onExport(format: GuideExportFormat) {
  const markdown = exportGuideMarkdown(localTitle.value, localSteps.value);
  const label = GUIDE_EXPORT_OPTIONS.find((item) => item.id === format)?.label ?? format;
  statusMessage.value = hasHiddenParts.value
    ? `Prepared ${label} export with unflattened hidden-part warnings.`
    : `Prepared ${label} export.`;
  emit('export', format, markdown);
}
</script>

<template>
  <section class="guide-view" aria-label="Guide editor">
    <header class="guide-bar">
      <label class="title-field">
        <span class="label">Guide title</span>
        <input
          type="text"
          class="input title-input"
          aria-label="Guide title"
          :value="localTitle"
          placeholder="Untitled guide"
          @input="onTitleInput"
        />
      </label>

      <div class="export-bar" role="group" aria-label="Export guide">
        <button
          v-for="option in GUIDE_EXPORT_OPTIONS"
          :key="option.id"
          type="button"
          class="btn"
          :class="{ primary: option.id === 'markdown' }"
          :aria-label="`Export as ${option.label}`"
          :title="option.title"
          @click="onExport(option.id)"
        >
          <AppIcon :name="exportIcon(option.id)" :size="15" />
          <span>{{ option.label }}</span>
        </button>
      </div>
    </header>

    <div v-if="hasHiddenParts" class="warn-banner" role="alert">
      <AppIcon name="warning" :size="16" />
      <span>{{ hiddenWarningText }}</span>
    </div>

    <p v-else-if="statusMessage" class="status-line" role="status">{{ statusMessage }}</p>

    <div class="guide-body">
      <ol v-if="localSteps.length > 0" class="steps" aria-label="Guide steps">
        <li
          v-for="(step, index) in localSteps"
          :key="step.id"
          class="step-card"
          :data-step-id="step.id"
          @keydown="onStepKeydown(index, $event)"
        >
          <div class="step-preview">
            <img
              v-if="previewSrc(step)"
              :src="previewSrc(step)!"
              :alt="step.heading.trim() || `Step ${index + 1} picture`"
              @error="onImageError(step.id)"
            />
            <div v-else class="preview-empty" aria-label="No picture preview">
              <AppIcon name="image" :size="20" />
              <span v-if="hasUnsafeHandle(step)" class="muted">Picture reference unavailable.</span>
              <span v-else class="muted">No picture</span>
            </div>
          </div>

          <div class="step-content">
            <div class="step-top">
              <span class="step-num" aria-hidden="true">{{ index + 1 }}</span>
              <input
                type="text"
                class="input step-heading"
                :aria-label="`Step ${index + 1} heading`"
                :value="step.heading"
                :placeholder="`Step ${index + 1}`"
                @input="onHeadingInput(step.id, $event)"
              />
            </div>

            <div v-if="hiddenLabel(step)" class="step-warn" role="note">
              <AppIcon name="warning" :size="14" />
              <span>{{ hiddenLabel(step) }}</span>
            </div>

            <textarea
              class="input step-text"
              rows="3"
              :aria-label="`Step ${index + 1} text`"
              :value="step.text"
              placeholder="Explain what to do in this step"
              @input="onTextInput(step.id, $event)"
            />

            <div class="step-actions" role="group" :aria-label="`Step ${index + 1} actions`">
              <button
                type="button"
                class="btn"
                :disabled="index === 0"
                :aria-label="`Move step ${index + 1} up`"
                title="Move up (Alt+Up)"
                @click="onMoveUp(index)"
              >
                <AppIcon name="up" :size="14" />
                <span>Move up</span>
              </button>

              <button
                type="button"
                class="btn"
                :disabled="index === localSteps.length - 1"
                :aria-label="`Move step ${index + 1} down`"
                title="Move down (Alt+Down)"
                @click="onMoveDown(index)"
              >
                <AppIcon name="down" :size="14" />
                <span>Move down</span>
              </button>

              <button
                type="button"
                class="btn"
                :disabled="index === localSteps.length - 1"
                :aria-label="`Join step ${index + 1} with next`"
                title="Join with next step"
                @click="onJoinNext(index)"
              >
                <AppIcon name="merge" :size="14" />
                <span>Join with next</span>
              </button>

              <button
                type="button"
                class="btn"
                :aria-label="`Mark or hide parts in step ${index + 1}`"
                title="Mark or hide parts"
                @click="onMarkStep(step.id)"
              >
                <AppIcon name="hide" :size="14" />
                <span>Mark / Hide</span>
              </button>

              <button
                type="button"
                class="btn danger"
                :aria-label="`Remove step ${index + 1}`"
                title="Remove step"
                @click="onRemoveStep(step.id)"
              >
                <AppIcon name="trash" :size="14" />
                <span>Remove</span>
              </button>
            </div>
          </div>
        </li>
      </ol>

      <p v-else class="empty-state muted">No steps in this guide yet.</p>
    </div>
  </section>
</template>

<style scoped>
.guide-view {
  display: grid;
  grid-template-rows: auto auto minmax(0, 1fr);
  min-height: 0;
  height: 100%;
  background: var(--canvas);
  color: var(--ink);
  font-family: var(--font);
  font-size: var(--text);
}

.guide-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-end;
  justify-content: space-between;
  gap: var(--gap-3);
  padding: var(--gap-3) var(--gap-4);
  background: var(--panel);
  border-bottom: 1px solid var(--line);
}

.title-field {
  display: grid;
  gap: var(--gap-1);
  flex: 1 1 240px;
  min-width: 200px;
  max-width: 460px;
}

.title-input {
  font-size: var(--text-l);
  font-weight: 600;
}

.export-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--gap-2);
}

.warn-banner {
  display: flex;
  align-items: center;
  gap: var(--gap-2);
  padding: var(--gap-2) var(--gap-4);
  background: var(--warn-tint);
  color: var(--warn);
  border-bottom: 1px solid var(--line);
  font-weight: 500;
}

.status-line {
  margin: 0;
  padding: var(--gap-2) var(--gap-4);
  background: var(--panel);
  color: var(--muted);
  border-bottom: 1px solid var(--line);
  font-size: var(--text-s);
}

.guide-body {
  min-height: 0;
  overflow-y: auto;
  padding: var(--gap-4);
}

.steps {
  display: grid;
  gap: var(--gap-3);
  list-style: none;
  margin: 0 auto;
  padding: 0;
  max-width: 980px;
}

.step-card {
  display: grid;
  grid-template-columns: 220px minmax(0, 1fr);
  gap: var(--gap-4);
  padding: var(--gap-3);
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r);
  box-shadow: var(--shadow-1);
}

.step-preview {
  display: grid;
  place-items: center;
  min-height: 132px;
  background: var(--sunken);
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  overflow: hidden;
}

.step-preview img {
  display: block;
  width: 100%;
  height: 100%;
  max-height: 220px;
  object-fit: cover;
}

.preview-empty {
  display: grid;
  justify-items: center;
  gap: var(--gap-1);
  padding: var(--gap-3);
  text-align: center;
  color: var(--muted);
  font-size: var(--text-s);
}

.step-content {
  display: grid;
  gap: var(--gap-2);
  min-width: 0;
  align-content: start;
}

.step-top {
  display: flex;
  align-items: center;
  gap: var(--gap-2);
  min-width: 0;
}

.step-num {
  display: inline-grid;
  place-items: center;
  flex: none;
  width: 26px;
  height: 26px;
  border-radius: var(--r-s);
  background: var(--tint);
  color: var(--tint-ink);
  font-size: var(--text-s);
  font-weight: 700;
  font-variant-numeric: tabular-nums;
}

.step-heading {
  flex: 1 1 auto;
  min-width: 0;
  font-weight: 600;
}

.step-warn {
  display: inline-flex;
  align-items: center;
  gap: var(--gap-1);
  justify-self: start;
  padding: 4px 8px;
  border-radius: var(--r-s);
  background: var(--warn-tint);
  color: var(--warn);
  font-size: var(--text-s);
  font-weight: 500;
}

.step-text {
  width: 100%;
  min-height: 68px;
  resize: vertical;
  font-family: inherit;
  line-height: 1.45;
}

.step-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--gap-2);
}

.empty-state {
  margin: var(--gap-6) auto;
  max-width: 480px;
  text-align: center;
}

.btn:focus-visible,
.input:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: 1px;
}

@media (max-width: 780px) {
  .step-card {
    grid-template-columns: minmax(0, 1fr);
  }

  .step-preview {
    min-height: 110px;
  }
}
</style>
