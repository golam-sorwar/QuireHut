<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef } from 'vue';
import type { CarePhones } from '@/bindings/CarePhones';
import { call } from '@/lib/bridge';
import { bytes } from '@/lib/format';

/** Explains which backup or support files are the newest of a device. It never removes anything. */
const props = defineProps<{ kind: 'backups' | 'support'; enabled: boolean; mac: boolean }>();
const reading = shallowRef<CarePhones | null>(null);
const pending = ref('');
const message = ref('');
const group = computed(() => reading.value?.[props.kind]);
const older = computed(() => group.value?.rows.some((row) => !row.keep));
const gap = computed(() => {
  switch (group.value?.status) {
    case 'Permission needed':
      return 'QuireHut may not look at phone backups yet. Allow protected app data in Permissions, then check again.';
    case 'Not allowed':
      return 'The system did not allow a look at all of these folders. What is missing is not known.';
    case 'Partial':
      return 'Only a part was read, so nothing here is called older.';
    default:
      return '';
  }
});
const advice = computed(() =>
  props.kind === 'backups'
    ? `An older backup can still hold something the newer one does not. Delete it in ${props.mac ? 'Finder' : 'the app that made it'}, once you are sure.`
    : 'Xcode copies these files again when you connect a device with that version. Delete older ones in Xcode or Finder.',
);
async function check() {
  if (!props.enabled || pending.value) return;
  const id = crypto.randomUUID();
  pending.value = id;
  message.value = '';
  try {
    const next = await call('carePhones', { id });
    if (pending.value === id) reading.value = next;
  } catch {
    if (pending.value === id) message.value = 'Could not read these folders. Check folder access, then try again.';
  } finally {
    if (pending.value === id) pending.value = '';
  }
}
function stop() {
  const id = pending.value;
  if (!id) return;
  pending.value = '';
  message.value = 'Stopped. Nothing was changed.';
  void call('cancelSystemCare', { id }).catch(() => {});
}
onBeforeUnmount(stop);
</script>
<template>
  <div class="phones" data-testid="sc-phones">
    <button v-if="pending" type="button" class="btn" data-testid="sc-phones-stop" @click="stop">Stop</button>
    <button v-else type="button" class="btn" data-testid="sc-phones-check" :disabled="!enabled" @click="check">
      {{ reading ? 'Check again' : 'Compare by device' }}
    </button>
    <p v-if="pending || message" role="status">{{ pending ? 'Reading sizes and dates…' : message }}</p>
    <template v-if="group">
      <p v-if="gap" class="care-note">{{ gap }}</p>
      <p v-else-if="!group.rows.length">None found in the usual place.</p>
      <ul v-if="group.rows.length" class="care-list">
        <li v-for="(row, i) in group.rows" :key="i">
          <span class="grow"
            ><bdi>{{ row.name }}</bdi>
            <small
              >{{ row.keep ? 'Keep' : 'A newer one exists for this device'
              }}<template v-if="kind === 'backups' && row.version"> · version {{ row.version }}</template
              ><template v-if="row.modified"> · changed {{ new Date(row.modified).toLocaleDateString() }}</template></small
            ></span
          >
          <strong>{{ row.partial ? 'At least ' : '' }}{{ bytes(row.bytes) }}</strong>
        </li>
      </ul>
      <p v-if="older">{{ advice }}</p>
    </template>
  </div>
</template>
<style scoped>
.phones {
  display: grid;
  gap: 8px;
  justify-items: start;
}
.care-list {
  width: 100%;
}
small {
  display: block;
}
</style>
