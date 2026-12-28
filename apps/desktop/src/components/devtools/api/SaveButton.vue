<script setup lang="ts">
import { label } from '@/lib/shortcuts';
/** Saves the project. It stays in reach of the keyboard when there is nothing to save, and says so. */
defineProps<{ clean: boolean }>();
const emit = defineEmits<{ save: [] }>();
</script>
<template>
  <button
    type="button"
    class="btn save"
    aria-label="Save project"
    :aria-disabled="clean || undefined"
    :title="clean ? 'Nothing to save' : 'Save project · ' + label('Mod+S')"
    @click="emit('save')"
  >
    Save
  </button>
</template>
<style scoped>
.save[aria-disabled='true'] {
  color: var(--muted);
  background: none;
  border-color: var(--line);
  box-shadow: none;
}
</style>
