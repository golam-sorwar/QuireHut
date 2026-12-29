<script setup lang="ts">
import { computed, onMounted, ref, shallowRef } from 'vue';
import type { ApiHistoryList } from '@/bindings/ApiHistoryList';
import AppIcon from '@/components/AppIcon.vue';
import EmptyScreen from '@/components/work/EmptyScreen.vue';
import { call } from '@/lib/bridge';
import { bytes } from '@/lib/format';
import AreaList from './AreaList.vue';
import { statusWords } from './response';

const history = shallowRef<ApiHistoryList>();
const pending = ref(false),
  confirm = ref(false),
  failure = ref('');
const query = ref(''),
  chosen = ref(0);
const when = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'medium' }),
  clock = new Intl.DateTimeFormat(undefined, { timeStyle: 'short' }),
  day = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' });
const entries = computed(() =>
  (history.value?.entries ?? []).map((item, index) => {
    const at = new Date(item.at),
      known = Number.isFinite(at.getTime());
    return {
      index,
      method: item.method,
      status: item.status,
      words: statusWords[item.status] ?? '',
      server: item.local ? 'This computer' : 'Other server',
      size: bytes(item.bytes),
      elapsed: item.elapsed,
      when: known ? when.format(at) : 'Unknown',
      time: known ? clock.format(at) : '',
      day: known ? day.format(at) : 'Unknown day',
    };
  }),
);
const found = computed(() => {
  const words = query.value.trim().toLowerCase().split(/\s+/).filter(Boolean);
  return entries.value.filter((item) => {
    const text = [item.method, item.status, item.words, item.server, item.when].join(' ').toLowerCase();
    return words.every((word) => text.includes(word));
  });
});
const current = computed(() => entries.value[chosen.value]);
async function refresh(clear = false) {
  if (pending.value) return;
  confirm.value = false;
  pending.value = true;
  failure.value = '';
  try {
    if (clear) await call('apiStudio', { ask: { act: 'clearHistory' } });
    history.value = (await call('apiStudio', { ask: { act: 'history' } })) as ApiHistoryList;
    chosen.value = 0;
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
    <AreaList
      v-model:query="query"
      title="History"
      label="Recent requests"
      search="Search history"
      :empty="history?.enabled === false ? 'Nothing is kept' : 'No requests yet'"
      :detail="history?.enabled === false ? undefined : 'Send one to see it here.'"
      :loading="pending && !history ? 'Reading history…' : undefined"
      :problem="failure"
      :total="history?.enabled === false ? 0 : entries.length"
      :found="found.length"
      :chosen="chosen"
      @retry="refresh()"
    >
      <template #actions>
        <button
          v-if="history?.enabled && entries.length"
          type="button"
          class="btn quiet"
          title="Clear history"
          aria-label="Clear history"
          :aria-expanded="confirm"
          :disabled="pending"
          @click="confirm = !confirm"
        >
          <AppIcon name="trash" :size="18" />
        </button>
      </template>
      <template v-if="confirm" #above>
        <div class="confirm" role="group" aria-label="Confirm clearing API history" @keydown.esc.stop="confirm = false">
          <span>Delete all API history on this computer?</span>
          <button type="button" class="btn" aria-label="Clear API history" @click="refresh(true)">Clear</button>
          <button type="button" class="btn" @click="confirm = false">Cancel</button>
        </div>
      </template>
      <template v-for="(item, i) in found" :key="item.index">
        <p v-if="item.day !== found[i - 1]?.day" class="day">{{ item.day }}</p>
        <button type="button" class="branch" :aria-pressed="chosen === item.index" @click="chosen = item.index">
          <b :data-method="item.method">{{ item.method }}</b>
          <span class="facts">
            <span class="clip">{{ item.status }} {{ item.words }}</span>
            <span class="clip">{{ item.server }} · {{ item.elapsed }} ms</span>
          </span>
          <span class="count">{{ item.time }}</span>
        </button>
      </template>
    </AreaList>
    <div class="details scroll">
      <p v-if="history && !history.saved" class="problem" role="alert">
        Couldn’t update the history file. Check access to the settings folder.
      </p>
      <EmptyScreen
        v-if="history?.enabled === false"
        kind="locked"
        sentence="History is off"
        detail="To keep recent requests, turn on history in Settings under Privacy."
      />
      <template v-else-if="current">
        <h2>
          <span :data-method="current.method">{{ current.method }}</span> {{ current.status }} {{ current.words }}
        </h2>
        <dl>
          <dt>When</dt>
          <dd>{{ current.when }}</dd>
          <dt>Server</dt>
          <dd>{{ current.server }}</dd>
          <dt>Time</dt>
          <dd>{{ current.elapsed }} ms</dd>
          <dt>Size</dt>
          <dd>{{ current.size }}</dd>
        </dl>
        <p class="hint">The last 500 replies stay on this computer as a summary. Addresses, headers and bodies are left out.</p>
      </template>
    </div>
  </section>
</template>
<style scoped>
.api-history {
  display: flex;
  flex: 1;
  min-width: 0;
  min-height: 0;
  font-size: 13px;
  font-variant-numeric: tabular-nums;
}
.confirm {
  display: flex;
  flex: none;
  flex-wrap: wrap;
  gap: 8px;
  margin: 0 8px 8px;
  padding: 12px;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r);
}
.confirm span {
  flex-basis: 100%;
}
.day {
  margin: 0;
  padding: 8px 8px 4px;
  color: var(--muted);
  font-size: 12px;
}
.branch {
  align-items: baseline;
}
.branch .count {
  white-space: nowrap;
}
.branch b {
  flex: none;
  min-width: 48px;
  font-size: 12px;
}
.facts {
  display: grid;
  min-width: 0;
}
.facts .clip + .clip {
  color: var(--muted);
  font-size: 12px;
  font-weight: 400;
}
.details {
  flex: 1;
  min-width: 0;
  padding: 16px;
}
h2 {
  margin: 0 0 16px;
  font-size: 16px;
}
dl {
  display: grid;
  grid-template-columns: max-content minmax(0, 1fr);
  gap: 8px 24px;
  margin: 0 0 16px;
}
dt {
  color: var(--muted);
}
dd {
  margin: 0;
}
</style>
