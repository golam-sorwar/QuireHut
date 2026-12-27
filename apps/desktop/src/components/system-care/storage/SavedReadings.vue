<script setup lang="ts">
import { computed, ref } from 'vue';
import type { SavedSpaceReading } from '@/bindings/SavedSpaceReading';
import { saveSettings, savingSettings, settings } from '@/lib/store';
import { sizeLabel } from '@/lib/system-care/storage/model';
import { plural } from '@/lib/format';
import AppIcon from '@/components/AppIcon.vue';

const props = defineProps<{ current: SavedSpaceReading | null; enabled: boolean }>();
const saved = computed(() => settings.careReadings);
const pending = ref(false),
  message = ref('');
const disabled = computed(() => !props.enabled || !!savingSettings.value || pending.value);
function sameReading(a: SavedSpaceReading, b: SavedSpaceReading | null | undefined) {
  return (
    !!b && a.at === b.at && a.logical === b.logical && a.recursive === b.recursive && a.free === b.free && a.files === b.files
  );
}
const alreadySaved = computed(() => saved.value.some((row) => sameReading(row, props.current)));
async function update(remove?: number) {
  if (disabled.value) return;
  const current = props.current;
  const keep = [...saved.value];
  if (remove === undefined) {
    if (!current || keep.length >= 12 || alreadySaved.value) return;
    keep.unshift(current);
  } else keep.splice(remove, 1);
  pending.value = true;
  message.value = '';
  try {
    await saveSettings({ careReadings: keep });
    message.value =
      saved.value.length !== keep.length || keep.some((row, i) => !sameReading(row, saved.value[i]))
        ? 'Could not confirm the change. Check saved readings.'
        : remove === undefined
          ? 'Reading saved on this device.'
          : 'Reading removed.';
  } finally {
    pending.value = false;
  }
}
</script>
<template>
  <section class="care-card" data-testid="sc-saved-readings">
    <div class="care-actions">
      <AppIcon name="bookmark" :size="18" />
      <h3 class="grow">Saved readings · {{ saved.length }} of 12</h3>
      <button
        v-if="current"
        type="button"
        class="btn"
        :disabled="disabled || !!alreadySaved || saved.length >= 12"
        data-testid="sc-save-totals"
        @click="update()"
      >
        <AppIcon name="save" :size="17" />{{ alreadySaved ? 'Saved' : 'Save totals' }}
      </button>
    </div>
    <p class="hint">
      Keep totals and dates on this device after quitting. Folder names stay private. Readings may belong to different locations.
    </p>
    <p v-if="saved.length >= 12" class="hint">Remove a saved reading to make room.</p>
    <p v-if="message" role="status" class="hint">{{ message }}</p>
    <ul v-if="saved.length" class="care-list">
      <li v-for="(row, index) in saved" :key="index">
        <div class="grow reading">
          <span>{{ new Date(row.at).toLocaleString() }}</span>
          <span class="hint">{{ row.recursive ? 'With subfolders' : 'Top level' }} · {{ plural(row.files, 'file') }}</span>
        </div>
        <div class="num reading">
          <span>{{ sizeLabel(row.logical) }} in files</span><span class="hint">{{ sizeLabel(row.free) }} available</span>
        </div>
        <button
          type="button"
          class="btn quiet"
          :disabled="disabled"
          :aria-label="'Remove reading from ' + new Date(row.at).toLocaleString()"
          @click="update(index)"
        >
          <AppIcon name="close" :size="16" />Remove
        </button>
      </li>
    </ul>
  </section>
</template>
<style scoped>
.reading {
  display: grid;
  min-width: 0;
  gap: 4px;
}
li {
  flex-wrap: wrap;
}
svg {
  color: var(--action);
}
</style>
