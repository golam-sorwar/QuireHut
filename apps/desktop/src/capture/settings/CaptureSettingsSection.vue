<script setup lang="ts">
import { computed, useId } from 'vue';
import type { CaptureSettings } from '@/bindings/CaptureSettings';
import type { CardCorner } from '@/capture/card/card';
import SegmentedControl from '@/components/SegmentedControl.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';

const LEAST_SECONDS = 2;
const MOST_SECONDS = 30;
const corners: { value: CardCorner; label: string }[] = [
  { value: 'top-left', label: 'Top left' },
  { value: 'top-right', label: 'Top right' },
  { value: 'bottom-left', label: 'Bottom left' },
  { value: 'bottom-right', label: 'Bottom right' },
];

/** `overlayByItself` says whether the overlay is on here as long as nobody chose. */
const props = defineProps<{ modelValue: CaptureSettings; overlayByItself: boolean }>();
const emit = defineEmits<{ 'update:modelValue': [value: CaptureSettings] }>();
const secondsId = useId();

const overlay = computed(() => (props.modelValue.native === 'auto' ? props.overlayByItself : props.modelValue.native === 'on'));
const corner = computed(() => corners.find((item) => item.value === props.modelValue.cardCorner)?.value ?? 'bottom-right');

function update(patch: Partial<CaptureSettings>) {
  emit('update:modelValue', { ...props.modelValue, ...patch });
}
function updateSeconds(event: Event) {
  const field = event.target as HTMLInputElement;
  const typed = Math.round(Number(field.value));
  const seconds =
    field.value.trim() && Number.isFinite(typed)
      ? Math.min(MOST_SECONDS, Math.max(LEAST_SECONDS, typed))
      : props.modelValue.cardSeconds;
  field.value = String(seconds);
  update({ cardSeconds: seconds });
}
</script>

<template>
  <section class="capture-settings" aria-label="Capture settings">
    <div class="group">
      <div class="group-name">Screen overlay</div>
      <div class="rows">
        <ToggleSwitch
          :model-value="overlay"
          label="Choose areas on a still picture of the screen"
          :hint="
            overlayByItself
              ? 'For Capture area and Capture screen. If it can’t open, the system picker opens and says why.'
              : 'Not tested on this system yet. When it is off or can’t open, the system picker opens.'
          "
          @update:model-value="update({ native: $event ? 'on' : 'off' })"
        />
      </div>
    </div>

    <div class="group">
      <div class="group-name">Small card</div>
      <div class="rows">
        <ToggleSwitch
          :model-value="modelValue.card"
          label="Show the small card"
          hint="After a picture from the screen overlay. When it is off, the picture opens in Capture &amp; Record."
          @update:model-value="update({ card: $event })"
        />
        <div class="item corner-item">
          <div>
            <h3>Card corner</h3>
            <p>Where the small card appears on the screen.</p>
          </div>
          <SegmentedControl
            class="corner-seg"
            :model-value="corner"
            label="Card corner"
            :options="corners"
            @update:model-value="update({ cardCorner: $event })"
          />
        </div>
        <div class="item">
          <div>
            <label :for="secondsId" class="item-title">Card time</label>
            <p>How long the card stays, from {{ LEAST_SECONDS }} to {{ MOST_SECONDS }} seconds. It waits while you use it.</p>
          </div>
          <div class="seconds-field">
            <input
              :id="secondsId"
              type="number"
              class="input seconds-input"
              :value="modelValue.cardSeconds"
              :min="LEAST_SECONDS"
              :max="MOST_SECONDS"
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
  .corner-item {
    flex-wrap: wrap;
    gap: 12px;
  }
  .item > :last-child {
    flex: 1 1 auto;
  }
  .capture-settings :deep(.seg) {
    min-width: 0;
  }
}
</style>
