<script setup lang="ts">
import { onMounted, ref, shallowRef } from 'vue';
import type { CareOrphans } from '@/bindings/CareOrphans';
import { plural } from '@/lib/format';
import { measured } from '@/lib/system-care/apps/sizes';
import { call } from '@/lib/bridge';
const emit = defineEmits<{ close: [] }>();
const report = shallowRef<CareOrphans>();
const picks = ref(new Set<string>());
const busy = ref(false);
const note = ref('');
async function check() {
  busy.value = true;
  picks.value = new Set();
  try {
    report.value = await call('careOrphans');
  } catch {
    note.value ||= 'These files could not be checked. Allow protected app data under Privacy first.';
  } finally {
    busy.value = false;
  }
}
function toggle(token: string) {
  const next = new Set(picks.value);
  if (!next.delete(token)) next.add(token);
  picks.value = next;
}
async function move() {
  if (!picks.value.size || busy.value) return;
  busy.value = true;
  try {
    const results = await call('careTrashOrphans', { tokens: [...picks.value] });
    const moved = results.filter((r) => r.status === 'trashed').length;
    const left = results.length - moved;
    note.value =
      (moved ? `${plural(moved, 'item')} moved to Trash. The space returns when you empty Trash.` : 'Nothing was moved.') +
      (left ? ` ${plural(left, 'item')} changed, belongs to an app again or could not be moved.` : '');
  } catch {
    note.value = 'Nothing was moved. Check again.';
  }
  await check();
}
onMounted(check);
</script>
<template>
  <section class="care-card" aria-label="Files without an app" data-testid="sc-orphans">
    <div class="care-actions">
      <h4 class="grow">Files without an app</h4>
      <button type="button" class="btn quiet" @click="emit('close')">Close</button>
    </div>
    <p v-if="note" role="status">{{ note }}</p>
    <p v-if="busy && !report" role="status">Comparing files with your apps…</p>
    <template v-if="report">
      <p v-if="!report.complete" class="care-note">
        Some apps could not be read, so nothing here can be moved: <bdi>{{ report.skipped.slice(0, 5).join(', ') }}</bdi>
      </p>
      <p v-else-if="report.items.length" class="hint">
        No installed app was found for these names. They can hold settings or documents, so nothing is selected. A tool without a
        window can also use such a folder. An app on a drive that is not connected can be missed, so connect your drives first.
      </p>
      <p v-if="!report.items.length">No such files were found.</p>
      <ul v-else>
        <li v-for="(item, index) in report.items" :key="item.token ?? index">
          <label>
            <input
              v-if="item.token"
              type="checkbox"
              :checked="picks.has(item.token)"
              :disabled="busy"
              @change="toggle(item.token)"
            />
            <span class="grow"
              ><bdi>{{ item.name }}</bdi
              ><small>{{ item.category }}{{ item.token ? '' : ' · Not sure' }}</small></span
            >
            <span class="num">{{ measured(item.bytes, item.partial) }}</span>
          </label>
        </li>
      </ul>
      <p v-if="report.limited" class="hint">Only the first {{ report.items.length }} are shown.</p>
      <button
        v-if="report.items.some((item) => item.token)"
        type="button"
        class="btn danger"
        :disabled="busy || !picks.size"
        data-testid="sc-orphans-move"
        @click="move"
      >
        Move {{ plural(picks.size, 'item') }} to Trash
      </button>
    </template>
  </section>
</template>
<style scoped>
ul {
  display: grid;
  gap: 4px;
  max-height: 320px;
  overflow: auto;
  margin: 0;
  padding: 0;
  list-style: none;
}
label {
  display: flex;
  align-items: center;
  gap: 10px;
  min-height: 36px;
}
input {
  flex: none;
  accent-color: var(--action);
}
.grow {
  min-width: 0;
  overflow-wrap: anywhere;
}
small {
  display: block;
  color: var(--muted);
}
</style>
