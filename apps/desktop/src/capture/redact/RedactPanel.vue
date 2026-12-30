<script setup lang="ts">
/** Controls for finding, reviewing and solidly covering private details in a picture. */
import { computed, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import { DEFAULT_REDACT_MODE, REDACT_LABELS, shouldShowOriginalNotice, type RedactBox, type RedactMode } from './redact';

const props = withDefaults(
  defineProps<{
    boxes: RedactBox[];
    mode?: RedactMode;
    scanning?: boolean;
    noticeDismissed?: boolean;
    canRemovePermanently?: boolean;
  }>(),
  {
    mode: DEFAULT_REDACT_MODE,
    scanning: false,
    noticeDismissed: false,
    canRemovePermanently: false,
  },
);

const emit = defineEmits<{
  'update:mode': [mode: RedactMode];
  'toggle-box': [id: string];
  scan: [];
  'dismiss-notice': [];
  'remove-permanently': [];
}>();

const confirmingRemove = ref(false);

const modeOptions: { value: RedactMode; label: string }[] = [
  { value: 'solid', label: 'Solid' },
  { value: 'pixelate', label: 'Pixels' },
  { value: 'blur', label: 'Blur' },
];

const hasHidden = computed(() => props.canRemovePermanently || props.boxes.some((box) => box.selected));
const selectedCount = computed(() => props.boxes.filter((box) => box.selected).length);
const showNotice = computed(() => shouldShowOriginalNotice(props.noticeDismissed, hasHidden.value));

function safeLabel(box: RedactBox): string {
  if (box.id.startsWith('saved-') && /^Area at \d+, \d+ \(\d+ × \d+ px\)$/.test(box.label)) {
    return box.label;
  }
  return Object.prototype.hasOwnProperty.call(REDACT_LABELS, box.kind) ? REDACT_LABELS[box.kind] : 'Private detail';
}

function openConfirm(): void {
  if (!props.canRemovePermanently) return;
  confirmingRemove.value = true;
}

function cancelConfirm(): void {
  confirmingRemove.value = false;
}

function confirmRemove(): void {
  confirmingRemove.value = false;
  emit('remove-permanently');
}
</script>

<template>
  <section class="redact-panel" aria-label="Hide private data">
    <div class="group">
      <div class="head-row">
        <span class="label">Cover style</span>
        <span v-if="selectedCount > 0" class="count">{{ selectedCount }} selected</span>
      </div>
      <SegmentedControl
        label="Cover style"
        :model-value="mode"
        :options="modeOptions"
        @update:model-value="emit('update:mode', $event)"
      />
      <p v-if="mode !== 'solid'" class="notice warn" role="status">
        <AppIcon name="warning" :size="16" />
        <span>Blurred or pixelated details can sometimes be recovered. Use Solid for private data.</span>
      </p>
    </div>

    <div class="group">
      <button type="button" class="btn primary scan-btn" :disabled="scanning" @click="emit('scan')">
        <AppIcon name="search" :size="16" />
        <span>{{ scanning ? 'Finding private data…' : 'Find private data' }}</span>
      </button>
      <p class="notice honest" role="note">
        <AppIcon name="info" :size="16" />
        <span>Some private details can be missed, so review every box yourself before sharing.</span>
      </p>
    </div>

    <div v-if="boxes.length > 0" class="group">
      <span class="label">Suggested areas</span>
      <ul class="suggestions" aria-label="Suggested private areas">
        <li v-for="(box, index) in boxes" :key="box.id" class="suggestion-row">
          <label class="suggestion-label">
            <input
              type="checkbox"
              :checked="box.selected"
              :aria-label="`Hide ${safeLabel(box)} ${index + 1}`"
              @change="emit('toggle-box', box.id)"
            />
            <span class="kind-name">{{ safeLabel(box) }}</span>
            <span class="kind-index">#{{ index + 1 }}</span>
          </label>
        </li>
      </ul>
    </div>
    <p v-else-if="!scanning" class="empty">No suggestions yet. Run Find private data or draw a cover box.</p>

    <div v-if="showNotice" class="original-notice" role="region" aria-label="Original kept in private library">
      <p class="original-copy">
        The original stays in your private library so you can adjust or undo these marks later. Shared copies only include the
        covered result.
      </p>
      <div v-if="!confirmingRemove" class="notice-actions">
        <button type="button" class="btn danger-outline" :disabled="!canRemovePermanently" @click="openConfirm">
          <AppIcon name="trash" :size="16" />
          <span>Remove hidden parts for good</span>
        </button>
        <button type="button" class="btn" @click="emit('dismiss-notice')">Got it</button>
      </div>
      <div v-else class="confirm-box" role="alertdialog" aria-label="Confirm permanent removal">
        <p class="confirm-copy">This replaces the saved original with the covered version and cannot be undone. Are you sure?</p>
        <div class="notice-actions">
          <button type="button" class="btn danger-fill" @click="confirmRemove">Yes, remove for good</button>
          <button type="button" class="btn" @click="cancelConfirm">Cancel</button>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.redact-panel {
  display: grid;
  gap: var(--gap-3);
  color: var(--ink);
  font-size: var(--text);
}
.group {
  display: grid;
  gap: var(--gap-2);
}
.head-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--gap-2);
}
.label {
  font-size: var(--text-s);
  font-weight: 600;
  color: var(--muted);
}
.count {
  font-size: var(--text-s);
  color: var(--tint-ink);
  background: var(--tint);
  padding: 2px 8px;
  border-radius: 999px;
}
.scan-btn {
  width: 100%;
  justify-content: center;
}
.notice {
  display: flex;
  align-items: flex-start;
  gap: var(--gap-2);
  margin: 0;
  padding: var(--gap-2) 10px;
  border-radius: var(--r-s);
  font-size: var(--text-s);
  line-height: 1.4;
}
.notice :deep(svg) {
  flex: 0 0 auto;
  margin-top: 1px;
}
.notice.warn {
  background: var(--warn-tint);
  color: var(--warn);
}
.notice.honest {
  background: var(--sunken);
  color: var(--muted);
}
.suggestions {
  list-style: none;
  margin: 0;
  padding: 0;
  display: grid;
  gap: 6px;
}
.suggestion-row {
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--panel);
  transition:
    border-color var(--fast),
    background var(--fast);
}
.suggestion-row:hover {
  border-color: var(--line-strong);
  background: var(--sunken);
}
.suggestion-label {
  display: flex;
  align-items: center;
  gap: var(--gap-2);
  min-height: 36px;
  padding: 6px 10px;
  cursor: pointer;
}
.suggestion-label input[type='checkbox'] {
  width: 16px;
  height: 16px;
  margin: 0;
  accent-color: var(--action);
}
.kind-name {
  flex: 1 1 auto;
  color: var(--ink);
  font-weight: 500;
}
.kind-index {
  font-size: var(--text-s);
  color: var(--faint);
}
.empty {
  margin: 0;
  color: var(--muted);
  font-size: var(--text-s);
  line-height: 1.4;
}
.original-notice {
  display: grid;
  gap: var(--gap-2);
  padding: var(--gap-3);
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--panel);
}
.original-copy,
.confirm-copy {
  margin: 0;
  font-size: var(--text-s);
  line-height: 1.45;
  color: var(--ink);
}
.notice-actions {
  display: flex;
  flex-wrap: wrap;
  gap: var(--gap-2);
}
.confirm-box {
  display: grid;
  gap: var(--gap-2);
  padding: var(--gap-2) 10px;
  border-radius: var(--r-s);
  background: var(--danger-tint);
  color: var(--danger);
}
.confirm-copy {
  color: var(--ink);
}
.danger-outline {
  border-color: var(--danger);
  color: var(--danger);
  background: transparent;
}
.danger-outline:hover:not(:disabled) {
  background: var(--danger-tint);
}
.danger-fill {
  border-color: var(--danger);
  background: var(--danger);
  color: var(--panel);
}
.btn:focus-visible,
.suggestion-label input[type='checkbox']:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: 2px;
}
</style>
