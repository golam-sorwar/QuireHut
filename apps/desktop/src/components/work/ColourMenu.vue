<script setup lang="ts">
import type { IconName } from '@/lib/icons';
import AppIcon from '@/components/AppIcon.vue';
import DropMenu from './DropMenu.vue';
/** `value` and `pick` use #rrggbb. An empty string means no colour of its own. */
const props = defineProps<{
  label: string;
  icon: IconName;
  none: string;
  value?: string;
  disabled?: boolean;
  /** Only these colours may be chosen. */
  only?: readonly (readonly [name: string, colour: string])[];
}>();
const emit = defineEmits<{ pick: [colour: string] }>();
const swatches = props.only ?? [
  ['Black', '#000000'],
  ['Dark grey', '#595959'],
  ['Grey', '#a6a6a6'],
  ['Light grey', '#e3e6ea'],
  ['White', '#ffffff'],
  ['Red', '#c62828'],
  ['Orange', '#e07b1a'],
  ['Yellow', '#f5c518'],
  ['Green', '#1e8e4e'],
  ['Blue', '#2456b8'],
  ['Teal', '#0f7f8c'],
  ['Purple', '#6b3fc0'],
  ['Pink', '#c2377e'],
  ['Brown', '#7a4b26'],
  ['Navy', '#1b2f5b'],
  ['Pale red', '#f9d6d5'],
  ['Pale orange', '#fde5cb'],
  ['Pale yellow', '#fff3bf'],
  ['Pale green', '#d0eadf'],
  ['Pale blue', '#d6e4fb'],
];
</script>
<template>
  <DropMenu :label="label" :disabled="disabled" plain>
    <template #trigger>
      <span class="pot"><AppIcon :name="icon" :size="18" /><span class="band" :style="{ backgroundColor: value }"></span></span>
    </template>
    <template #default="{ close }">
      <button
        type="button"
        class="btn quiet none"
        @click="
          close();
          emit('pick', '');
        "
      >
        {{ none }}
      </button>
      <div class="swatches">
        <button
          v-for="[name, colour] in swatches"
          :key="colour"
          type="button"
          class="swatch"
          :title="name"
          :aria-label="name"
          :aria-pressed="colour === value?.toLowerCase()"
          :style="{ backgroundColor: colour }"
          @click="
            close();
            emit('pick', colour);
          "
        ></button>
      </div>
      <label v-if="!only" class="own"
        >Another colour<input
          type="color"
          :value="value || '#2456b8'"
          @change="
            close();
            emit('pick', ($event.target as HTMLInputElement).value);
          "
      /></label>
    </template>
  </DropMenu>
</template>
<style scoped>
.pot {
  display: grid;
  justify-items: center;
}
.pot svg {
  margin-bottom: -1px;
}
.band {
  width: 18px;
  height: 7px;
  border: 1.5px solid var(--muted);
  border-radius: 1px;
}
.none {
  width: 100%;
  min-height: 30px;
  margin-bottom: 8px;
}
.swatches {
  display: grid;
  grid-template-columns: repeat(5, 26px);
  gap: 6px;
}
.swatch {
  width: 26px;
  height: 26px;
  padding: 0;
  border: 1px solid var(--line-strong);
  border-radius: 6px;
}
.swatch[aria-pressed='true'],
.swatch:focus-visible {
  outline: 2px solid var(--action);
  outline-offset: 1px;
}
.own {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin-top: 10px;
}
.own input {
  width: 40px;
  height: 28px;
  padding: 1px;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 6px;
}
</style>
