<script setup lang="ts">
import { computed, ref } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import NoticeLine from '@/components/work/NoticeLine.vue';
import { notebook, problem, stoppedRestore, type NoteList } from '../notebook';

/** Says what became of a restore that was stopped. One that can't be taken back can be left as it is. */
const props = defineProps<{ restore: NonNullable<NoteList['restore']>; busy: boolean }>();
const emit = defineEmits<{ again: []; seen: []; left: [] }>();
const waits = computed(() => /waiting|unreadable/i.test(props.restore.state));
const onlyReminders = computed(() => props.restore.state === 'remindersWaiting');
const asking = ref(false),
  leaving = ref(false),
  error = ref('');
function ask() {
  error.value = '';
  asking.value = true;
}
async function leave() {
  leaving.value = true;
  error.value = '';
  try {
    await notebook({ act: 'leaveRestore' });
    asking.value = false;
    emit('left');
  } catch (e) {
    error.value = problem(e);
  } finally {
    leaving.value = false;
  }
}
</script>
<template>
  <div>
    <NoticeLine
      :tone="restore.state === 'finished' ? 'info' : 'check'"
      :message="stoppedRestore(restore)"
      :action="
        waits ? { label: 'Try again', run: () => emit('again'), disabled: busy } : { label: 'Dismiss', run: () => emit('seen') }
      "
    >
      <button v-if="waits" type="button" class="btn" :disabled="busy" @click="ask">Keep the notebook as it is…</button>
    </NoticeLine>
    <ModalDialog v-if="asking" title="Keep the notebook as it is?" @close="!leaving && (asking = false)">
      <div class="stack">
        <p v-if="onlyReminders">
          Your notes and files stay as they are now. Some reminders of the backup may be missing, so check your reminders. You can
          restore a backup again.
        </p>
        <p v-else>
          Your notes and files stay as they are now. Some can be from the backup. QuireHut stops trying to take the restore back,
          and you can restore a backup again.
        </p>
        <p v-if="!onlyReminders">
          Nothing is deleted. Look for earlier words in the version history of a note and in Deleted. The rest is in a folder
          whose name starts with <strong>kept-note-restore</strong>, in QuireHut’s settings folder.
        </p>
        <p v-if="error" role="alert">{{ error }}</p>
        <div class="actions">
          <button type="button" class="btn" :disabled="leaving" @click="asking = false">Cancel</button>
          <button type="button" class="btn primary" :disabled="leaving" @click="leave">Keep the notebook as it is</button>
        </div>
      </div>
    </ModalDialog>
  </div>
</template>
<style scoped>
.btn:not(.primary) {
  color: var(--ink);
}
.stack {
  max-width: 440px;
}
[role='alert'] {
  color: var(--danger);
}
</style>
