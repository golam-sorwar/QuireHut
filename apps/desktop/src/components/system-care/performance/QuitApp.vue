<script setup lang="ts">
import { ref, watch } from 'vue';
import { call } from '@/lib/bridge';
/** Ask an open app to close. Force is offered only after it was asked and is still open. */
const props = defineProps<{ token: string; name: string; asked?: boolean; disabled?: boolean }>();
const confirming = ref(false);
const busy = ref(false);
const note = ref('');
watch(
  () => [props.name, props.asked],
  () => (confirming.value = false),
);
async function quit(force: boolean) {
  busy.value = true;
  confirming.value = false;
  try {
    const taken = await call('careQuitApp', { token: props.token, force });
    note.value = !taken
      ? `${props.name} did not take the request. Close it from its own window.`
      : force
        ? `${props.name} was forced to quit.`
        : `${props.name} was asked to close. It may ask about unsaved work. Check again to see whether it closed.`;
  } catch {
    note.value = `${props.name} changed or closed. Check again.`;
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <div class="quit">
    <div v-if="confirming" class="care-note" role="alert">
      <p>Force quit ends {{ name }} at once. Work that is not saved is lost.</p>
      <div class="care-actions">
        <button type="button" class="btn danger" :disabled="busy || disabled" data-testid="sc-force-confirm" @click="quit(true)">
          Force quit
        </button>
        <button type="button" class="btn" @click="confirming = false">Cancel</button>
      </div>
    </div>
    <div v-else class="care-actions">
      <button type="button" class="btn" :disabled="busy || disabled" data-testid="sc-quit" @click="quit(false)">Quit app</button>
      <button
        v-if="asked"
        type="button"
        class="btn quiet"
        :disabled="busy || disabled"
        data-testid="sc-force"
        @click="confirming = true"
      >
        Force quit…
      </button>
    </div>
    <p v-if="note" class="hint" role="status">{{ note }}</p>
  </div>
</template>
<style scoped>
.quit {
  display: grid;
  gap: 8px;
}
</style>
