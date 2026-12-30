<script setup lang="ts">
import { computed, useId } from 'vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import {
  CAPTURE_FORMATS,
  CAPTURE_NAME_TOKENS,
  CARD_CORNERS,
  MAX_CARD_SECONDS,
  MAX_NAME_STEM_LENGTH,
  MIN_CARD_SECONDS,
  clampCardSeconds,
  cleanNamePatternInput,
  describeFolderError,
  liveNameExample,
  normaliseAfterSettings,
  type CaptureAfterSettings,
  type FolderStatus,
} from './after';

const props = withDefaults(
  defineProps<{
    modelValue: CaptureAfterSettings;
    folderStatus?: FolderStatus;
    canChooseFolder?: boolean;
  }>(),
  {
    folderStatus: 'none',
    canChooseFolder: true,
  },
);

const emit = defineEmits<{
  (e: 'update:modelValue', value: CaptureAfterSettings): void;
  (e: 'choose-folder'): void;
}>();

const patternId = useId();
const patternHintId = useId();
const secondsId = useId();

const current = computed(() => normaliseAfterSettings(props.modelValue));
const formatOptions = CAPTURE_FORMATS.map((item) => ({ value: item.value, label: item.label }));
const cornerOptions = CARD_CORNERS.map((item) => ({ value: item.value, label: item.label }));

const nameExample = computed(() => liveNameExample(props.modelValue.namePattern, current.value.format));

const folderError = computed(() => {
  if (props.folderStatus === 'missing' || props.folderStatus === 'full' || props.folderStatus === 'denied') {
    return describeFolderError(props.folderStatus);
  }
  return '';
});

const folderStatusText = computed(() => {
  if (current.value.folderChosen || props.folderStatus === 'ok') {
    return current.value.folderLabel ? `Folder chosen: ${current.value.folderLabel}` : 'Folder chosen';
  }
  return 'No folder chosen yet.';
});

function update(patch: Partial<CaptureAfterSettings>) {
  emit('update:modelValue', normaliseAfterSettings({ ...current.value, ...patch }));
}

function updatePattern(event: Event) {
  const value = cleanNamePatternInput((event.target as HTMLInputElement).value);
  emit('update:modelValue', { ...current.value, namePattern: value });
}

function commitPattern() {
  if (props.modelValue.namePattern !== current.value.namePattern) {
    emit('update:modelValue', current.value);
  }
}

function updateSeconds(event: Event) {
  const value = clampCardSeconds((event.target as HTMLInputElement).value);
  update({ cardSeconds: value });
}
</script>

<template>
  <section class="capture-settings" aria-label="Capture settings">
    <div class="group">
      <div class="group-name">After a capture</div>
      <div class="rows">
        <ToggleSwitch
          :model-value="current.copy"
          label="Copy after capture"
          hint="Place new captures on the clipboard right away."
          @update:model-value="update({ copy: $event })"
        />
        <ToggleSwitch
          :model-value="current.showCard"
          label="Show the small card"
          hint="Briefly show quick actions in a corner after capturing."
          @update:model-value="update({ showCard: $event })"
        />
        <ToggleSwitch
          :model-value="current.openMarks"
          label="Open marking tools"
          hint="Open new pictures ready for arrows, text and highlights."
          @update:model-value="update({ openMarks: $event })"
        />
        <div v-if="canChooseFolder" class="folder-block">
          <ToggleSwitch
            :model-value="current.saveToFolder"
            label="Save to a folder"
            hint="Save a copy of each capture automatically without overwriting existing files."
            @update:model-value="update({ saveToFolder: $event })"
          />
          <div class="folder-row">
            <p v-if="folderError" class="folder-error" role="alert" data-testid="capture-folder-error">
              {{ folderError }}
            </p>
            <p v-else class="folder-status" data-testid="capture-folder-status">
              {{ folderStatusText }}
            </p>
            <button type="button" class="btn" @click="emit('choose-folder')">Choose folder</button>
          </div>
        </div>
      </div>
    </div>

    <div class="group">
      <div class="group-name">Files</div>
      <div class="rows">
        <div class="item">
          <div>
            <h3>Format</h3>
            <p>Choose the image format used for saved screenshots.</p>
          </div>
          <SegmentedControl
            :model-value="current.format"
            label="Capture format"
            :options="formatOptions"
            @update:model-value="update({ format: $event })"
          />
        </div>

        <div class="item pattern-item">
          <div class="pattern-info">
            <label :for="patternId" class="item-title">File name pattern</label>
            <p :id="patternHintId">
              Available tokens:
              <code v-for="token in CAPTURE_NAME_TOKENS" :key="token" class="token">{{ token }}</code>
            </p>
            <p class="example-line">
              Example: <span class="example" data-testid="capture-name-example">{{ nameExample }}</span>
            </p>
          </div>
          <input
            :id="patternId"
            type="text"
            class="input pick"
            :value="modelValue.namePattern"
            :maxlength="MAX_NAME_STEM_LENGTH"
            aria-label="File name pattern"
            :aria-describedby="patternHintId"
            @input="updatePattern"
            @change="commitPattern"
          />
        </div>
      </div>
    </div>

    <div class="group">
      <div class="group-name">Small card</div>
      <div class="rows">
        <div class="item corner-item">
          <div>
            <h3>Card corner</h3>
            <p>Choose where the small capture card appears on screen.</p>
          </div>
          <SegmentedControl
            class="corner-seg"
            :model-value="current.cardCorner"
            label="Card corner"
            :options="cornerOptions"
            @update:model-value="update({ cardCorner: $event })"
          />
        </div>

        <div class="item">
          <div>
            <label :for="secondsId" class="item-title">Card time</label>
            <p>How long the card stays open before closing ({{ MIN_CARD_SECONDS }} to {{ MAX_CARD_SECONDS }} seconds).</p>
          </div>
          <div class="seconds-field">
            <input
              :id="secondsId"
              type="number"
              class="input seconds-input"
              :value="current.cardSeconds"
              :min="MIN_CARD_SECONDS"
              :max="MAX_CARD_SECONDS"
              step="1"
              aria-label="Card time in seconds"
              @change="updateSeconds"
            />
            <span class="unit">seconds</span>
          </div>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.capture-settings {
  display: grid;
  gap: 18px;
  min-width: 0;
}
.group {
  border: 1px solid var(--line);
  border-radius: 16px;
  padding: 0 18px;
  background: color-mix(in srgb, var(--canvas) 45%, var(--panel));
  min-width: 0;
}
.group-name {
  padding: 14px 2px 0;
  font-size: 11.5px;
  font-weight: 650;
  letter-spacing: 0.07em;
  text-transform: uppercase;
  color: var(--faint);
}
.rows {
  display: grid;
  padding-bottom: 4px;
}
.rows > * {
  padding: 14px 0;
}
.rows > * + * {
  border-top: 1px solid var(--line);
}
.item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: clamp(16px, 3vw, 36px);
  min-width: 0;
}
.item > div:first-child {
  min-width: 0;
}
.item h3,
.item-title {
  display: block;
  font-size: 13.5px;
  font-weight: 600;
}
.item p {
  margin-top: 2px;
  color: var(--muted);
  font-size: 13px;
  line-height: 1.45;
  max-width: 54ch;
}
.item > :last-child {
  flex: none;
}
.folder-block {
  display: grid;
  gap: 10px;
}
.folder-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  flex-wrap: wrap;
}
.folder-status {
  color: var(--muted);
  font-size: 13px;
  line-height: 1.4;
}
.folder-error {
  flex: 1 1 280px;
  padding: 8px 12px;
  border-radius: 10px;
  background: var(--danger-tint);
  color: var(--danger);
  font-size: 13px;
  line-height: 1.4;
}
.pick {
  width: min(260px, 100%);
}
.token {
  display: inline-block;
  margin: 0 4px 0 0;
  padding: 1px 6px;
  border-radius: 6px;
  border: 1px solid var(--line);
  background: var(--panel);
  color: var(--ink);
  font-size: 12px;
}
.example-line {
  margin-top: 6px;
}
.example {
  font-family: var(--mono, ui-monospace, SFMono-Regular, Menlo, monospace);
  font-size: 12.5px;
  color: var(--ink);
  word-break: break-all;
}
.seconds-field {
  display: flex;
  align-items: center;
  gap: 8px;
}
.seconds-input {
  width: 78px;
  text-align: center;
}
.unit {
  color: var(--muted);
  font-size: 13px;
}
.capture-settings :deep(.seg) {
  min-width: 196px;
  padding: 4px;
  border: 1px solid var(--line);
  border-radius: 11px;
  background: var(--canvas);
}
.capture-settings :deep(.seg > button) {
  min-height: 30px;
  padding: 0 10px;
  border-radius: 8px;
  white-space: nowrap;
}
.capture-settings :deep(.seg > button[aria-checked='true']) {
  background: var(--panel);
  box-shadow: var(--shadow-1);
}
.capture-settings :deep(.corner-seg) {
  flex-wrap: wrap;
  min-width: 0;
}
@media (max-width: 820px) {
  .item,
  .corner-item,
  .pattern-item {
    flex-wrap: wrap;
    gap: 12px;
  }
  .item > :last-child {
    flex: 1 1 auto;
  }
  .pick {
    width: 100%;
  }
  .capture-settings :deep(.seg) {
    min-width: 0;
  }
}
</style>
