<script setup lang="ts">
import { onMounted, ref, shallowRef } from 'vue';
import type { ApiHistoryList } from '@/bindings/ApiHistoryList';
import { call } from '@/lib/bridge';
import { bytes } from '@/lib/format';

const history = shallowRef<ApiHistoryList>();
const pending = ref(false),
  confirm = ref(false),
  failure = ref('');
const when = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'medium' });
async function refresh(clear = false) {
  if (pending.value) return;
  confirm.value = false;
  pending.value = true;
  failure.value = '';
  try {
    if (clear) await call('apiStudio', { ask: { act: 'clearHistory' } });
    history.value = (await call('apiStudio', { ask: { act: 'history' } })) as ApiHistoryList;
  } catch {
    failure.value = 'Couldn’t update API history. Check access to the settings folder and try again.';
  } finally {
    pending.value = false;
  }
}
onMounted(() => refresh());
</script>
<template>
  <section class="api-history" aria-label="API history" :aria-busy="pending">
    <header>
      <h2>History</h2>
      <button
        v-if="history?.enabled && !confirm && history.entries.length"
        type="button"
        class="btn quiet"
        aria-label="Clear history"
        :disabled="pending"
        @click="confirm = true"
      >
        Clear history
      </button>
    </header>
    <div v-if="confirm" class="confirm" role="group" aria-label="Confirm clearing API history" @keydown.esc="confirm = false">
      <span>Delete all API history on this computer?</span>
      <button type="button" class="btn" @click="confirm = false">Cancel</button>
      <button type="button" class="btn" aria-label="Clear API history" @click="refresh(true)">Clear API history</button>
    </div>
    <p role="alert" v-if="failure">{{ failure }} <button type="button" class="btn" @click="refresh()">Retry</button></p>
    <p role="alert" v-if="history && !history.saved">Couldn’t update the history file. Check access to the settings folder.</p>
    <template v-if="history">
      <p v-if="!history.enabled" role="status">
        History is off. To keep recent requests, turn on history in Settings under Privacy.
      </p>
      <template v-else>
        <p class="hint">The last 500 replies stay on this computer as a summary. Addresses, headers and bodies are left out.</p>
        <p v-if="!history.entries.length" role="status">No requests yet. Send one to see it here.</p>
        <div v-else class="scroll">
          <table aria-label="Recent requests">
            <thead>
              <tr>
                <th scope="col">When</th>
                <th scope="col">Method</th>
                <th scope="col">Server</th>
                <th scope="col">Status</th>
                <th scope="col">Time</th>
                <th scope="col">Size</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="(item, index) in history.entries" :key="index">
                <td>{{ Number.isFinite(new Date(item.at).getTime()) ? when.format(item.at) : 'Unknown' }}</td>
                <td>
                  <strong :data-method="item.method">{{ item.method }}</strong>
                </td>
                <td>{{ item.local ? 'This computer' : 'Other server' }}</td>
                <td>{{ item.status }}</td>
                <td>{{ item.elapsed }} ms</td>
                <td>{{ bytes(item.bytes) }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </template>
    </template>
  </section>
</template>
<style scoped>
.api-history {
  min-width: 0;
  font-size: 13px;
  font-variant-numeric: tabular-nums;
}
header,
.confirm {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
}
h2 {
  font-size: 16px;
  margin: 0 auto 0 0;
}
table {
  width: 100%;
  border-collapse: collapse;
  white-space: nowrap;
}
th,
td {
  text-align: left;
  padding: 9px 12px;
  border-bottom: 1px solid var(--line);
}
th:first-child,
td:first-child {
  padding-left: 0;
}
[data-method='GET'] {
  color: var(--tint-ink);
}
[data-method='POST'] {
  color: var(--warn);
}
[data-method='PUT'],
[data-method='PATCH'] {
  color: var(--api-blue);
}
[data-method='DELETE'] {
  color: var(--danger);
}
</style>
