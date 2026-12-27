<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue';
import { call } from '@/lib/bridge';
import AppIcon from '@/components/AppIcon.vue';
import CareIcon from '../CareIcon.vue';

const props = defineProps<{ busy: boolean; automatic?: boolean }>();
const pending = ref(false);
const checked = ref(false);
const reading = ref<{ date: string; source: string; snapshot: boolean }>();
let alive = true;
onBeforeUnmount(() => (alive = false));
onMounted(() => {
  if (props.automatic) void check();
});

async function check() {
  if (pending.value || props.busy) return;
  pending.value = true;
  reading.value = undefined;
  try {
    const { recordedAt, source, snapshot } = await call('careBackup');
    if (
      !alive ||
      recordedAt === null ||
      !Number.isSafeInteger(recordedAt) ||
      recordedAt < 946684800000 ||
      recordedAt > Date.now()
    )
      return;
    if (snapshot ? !['Time Machine', 'Timeshift'].includes(source) : source !== 'Windows Backup') return;
    const date = new Date(recordedAt).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
    reading.value = { date, source, snapshot };
  } catch {
    // An unsupported provider or inaccessible record says nothing about backup status.
  } finally {
    if (alive) {
      checked.value = true;
      pending.value = false;
    }
  }
}
</script>
<template>
  <div class="care-actions">
    <CareIcon name="safety" class="art" />
    <div class="grow" role="status" aria-live="polite">
      <p v-if="pending">Checking local backup records…</p>
      <template v-else-if="reading">
        <h3>{{ reading.source }} {{ reading.snapshot ? 'snapshot record' : 'success record' }}</h3>
        <p>{{ reading.date }}</p>
        <p v-if="reading.snapshot" class="hint">A snapshot record cannot confirm a separate backup.</p>
        <p v-else class="hint">Verify that the backup includes the files you need.</p>
      </template>
      <template v-else>
        <p>Last successful backup unknown.</p>
        <p v-if="checked" class="hint">No usable local record. Check your backup app.</p>
      </template>
    </div>
    <button class="btn" type="button" :disabled="busy || pending" data-testid="sc-backup-check" @click="check">
      <AppIcon name="history" :size="16" />{{ checked ? 'Check again' : 'Check backups' }}
    </button>
  </div>
</template>
<style scoped>
.art {
  width: 54px;
  height: 54px;
}
</style>
