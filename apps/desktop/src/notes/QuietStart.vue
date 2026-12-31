<script setup lang="ts">
import { onMounted, ref } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { quietStart } from '@/lib/bridge';
import { remembered } from '@/components/work/panels';

const emit = defineEmits<{ close: [] }>();
const enabled = ref(false),
  initial = ref(false),
  available = ref(false),
  busy = ref(true),
  notice = ref('');
function close() {
  if (!busy.value) emit('close');
}
async function check(save = false) {
  busy.value = true;
  notice.value = '';
  try {
    const status = await quietStart(save ? enabled.value : undefined);
    available.value = status.available;
    initial.value = enabled.value = status.enabled;
    if (save) {
      // Who chose here has the answer already. The question after the first reminder is not asked again.
      remembered<boolean>('notes.askedStart', false).value = true;
      emit('close');
    }
  } catch {
    notice.value = 'Couldn’t check or change this login item. Review your system’s startup settings.';
  } finally {
    busy.value = false;
  }
}
onMounted(() => check());
</script>
<template>
  <ModalDialog title="Start at login" @close="close">
    <form class="startup" @submit.prevent="check(true)">
      <label
        ><input type="checkbox" v-model="enabled" :disabled="busy || (!available && !initial)" /> Start QuireHut quietly with the
        computer</label
      >
      <p>
        When you sign in, reminders can run without opening a window. Use the QuireHut icon by the clock to open the window or
        quit.
      </p>
      <p v-if="notice" role="alert">{{ notice }}</p>
      <p v-else-if="!busy && !available" role="status">A tray icon is needed to start quietly on this computer.</p>
      <div class="row">
        <button type="button" class="btn" :disabled="busy" @click="close">Cancel</button
        ><button type="submit" class="btn primary" :disabled="busy || enabled === initial">Save</button>
      </div>
    </form>
  </ModalDialog>
</template>
<style scoped>
.startup {
  max-width: 390px;
}
.startup label {
  display: flex;
  align-items: center;
  gap: 8px;
  font-weight: 600;
}
.startup p {
  line-height: 1.55;
  color: var(--muted);
}
.startup .row {
  justify-content: flex-end;
  gap: 8px;
}
</style>
