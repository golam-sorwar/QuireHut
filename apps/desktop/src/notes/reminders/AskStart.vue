<script setup lang="ts">
import { ref, watch } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { remembered } from '@/components/work/panels';
import { native, quietStart } from '@/lib/bridge';
import { report } from '@/lib/store';
import { firstTimed } from './schedule';
/** Asked once, after the first reminder with a time: only a program that runs can remind. */
const asked = remembered<boolean>('notes.askedStart', false);
const open = ref(false),
  busy = ref(false);
watch(
  firstTimed,
  async (on) => {
    if (!on || asked.value || !native || open.value) return;
    const now = await quietStart().catch(() => undefined);
    if (now?.available && !now.enabled) open.value = true;
  },
  { immediate: true },
);
async function answer(yes: boolean) {
  busy.value = true;
  try {
    if (yes) await quietStart(true);
    asked.value = true;
    open.value = false;
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <ModalDialog v-if="open" title="Start quietly with the computer?" @close="!busy && answer(false)">
    <div class="ask">
      <p>
        Reminders arrive only while QuireHut is running. Nothing appears while it is closed. It can start without a window when
        you sign in.
      </p>
      <p class="muted">You can change this at any time under Tools, Start at login.</p>
      <div class="actions">
        <button type="button" class="btn" :disabled="busy" @click="answer(false)">No</button>
        <button type="button" class="btn primary" :disabled="busy" @click="answer(true)">Yes, start quietly</button>
      </div>
    </div>
  </ModalDialog>
</template>
<style scoped>
.ask {
  display: grid;
  gap: 12px;
  max-width: 400px;
}
</style>
