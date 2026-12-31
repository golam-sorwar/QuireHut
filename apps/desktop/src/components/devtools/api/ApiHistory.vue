<script setup lang="ts">
import { computed, onMounted, ref, shallowRef, watch } from 'vue';
import type { ApiHistoryList } from '@/bindings/ApiHistoryList';
import type { ApiHistorySource } from '@/bindings/ApiHistorySource';
import AppIcon from '@/components/AppIcon.vue';
import EmptyScreen from '@/components/work/EmptyScreen.vue';
import { call } from '@/lib/bridge';
import { bytes } from '@/lib/format';
import { clearedHistory, savingSettings, settings } from '@/lib/store';
import { answersCleared } from './kept';
import AreaList from './AreaList.vue';
import { outcomes, type Outcome } from './outcome';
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
function identify(source?: ApiHistorySource) {
  if (!source || typeof source !== 'object') return;
  const number = 'send' in source ? source.send : 'run' in source ? source.run : source.schema;
  if (!Number.isInteger(number) || number < 1 || number > 0xffffffff) return;
  const action = 'send' in source ? 'Send' : 'run' in source ? 'Run' : 'Schema';
  return { number, label: `Request ${number} · ${action}` };
}
const entries = computed(() =>
  (history.value?.entries ?? []).map((item, index) => {
    const at = new Date(item.at),
      known = Number.isFinite(at.getTime());
    const { outcome = 'answered' }: { outcome?: Outcome; status: number | null } = item;
    return {
      index,
      source: identify(item.source),
      method: item.method,
      status: item.status,
      words: item.status == null ? '' : (statusWords[item.status] ?? ''),
      outcome: outcomes[outcome],
      uncertain: outcome === 'uncertain',
      server: item.local ? 'This computer' : 'Other server',
      size: item.bytes == null ? 'Unknown' : bytes(item.bytes),
      elapsed: item.elapsed == null ? 'Unknown' : item.elapsed + ' ms',
      when: known ? when.format(at) : 'Unknown',
      time: known ? clock.format(at) : '',
      day: known ? day.format(at) : 'Unknown day',
    };
  }),
);
const found = computed(() => {
  // A status or a date containing the same digit is not a match for “Request 2”.
  const request = /\brequest\s+(\d+)\b/i;
  const number = query.value.match(request)?.[1];
  const words = query.value.replace(request, '').toLowerCase().split(/\s+/).filter(Boolean);
  return entries.value.filter((item) => {
    if (number && item.source?.number !== Number(number)) return false;
    const text = [item.source?.label, item.method, item.status, item.words, item.outcome, item.server, item.when]
      .join(' ')
      .toLowerCase();
    return words.every((word) => text.includes(word));
  });
});
const current = computed(() => found.value.find((item) => item.index === chosen.value) ?? found.value[0]);
function reset() {
  history.value = { enabled: settings.keepRecents, saved: true, answers: false, entries: [] };
  query.value = '';
  failure.value = '';
  confirm.value = false;
  pending.value = false;
}
watch(clearedHistory, reset, { flush: 'sync' });
watch(
  () => settings.keepRecents && !savingSettings.value,
  (enabled) => {
    if (enabled && history.value?.enabled === false) void refresh();
  },
);
async function refresh(clear = false) {
  if (pending.value) return;
  const generation = clearedHistory.value;
  confirm.value = false;
  pending.value = true;
  failure.value = '';
  try {
    if (clear) {
      await call('apiStudio', { ask: { act: 'clearHistory' } });
      answersCleared();
      if (generation === clearedHistory.value) reset();
      return;
    }
    const list = (await call('apiStudio', { ask: { act: 'history' } })) as ApiHistoryList;
    if (generation !== clearedHistory.value) return;
    history.value = list;
    chosen.value = 0;
  } catch {
    if (generation === clearedHistory.value)
      failure.value = 'Couldn’t update API history. Check access to the settings folder and try again.';
  } finally {
    if (generation === clearedHistory.value) pending.value = false;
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
      :chosen="current?.index"
      @retry="refresh()"
    >
      <template #actions>
        <button
          v-if="history?.enabled && (entries.length || history.answers)"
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
          <span>Delete all API history and kept replies on this computer?</span>
          <button type="button" class="btn" aria-label="Clear API history" @click="refresh(true)">Clear</button>
          <button type="button" class="btn" @click="confirm = false">Cancel</button>
        </div>
      </template>
      <template v-for="(item, i) in found" :key="item.index">
        <p v-if="item.day !== found[i - 1]?.day" class="day">{{ item.day }}</p>
        <button type="button" class="branch" :aria-pressed="current?.index === item.index" @click="chosen = item.index">
          <span class="row wrap">
            <b :data-method="item.method">{{ item.method }}</b>
            <span v-if="item.source">{{ item.source.label }}</span>
          </span>
          <span>{{ item.status }} {{ item.words }} {{ item.outcome }}</span>
          <span class="facts">{{ item.server }} · {{ item.elapsed }} · {{ item.time }}</span>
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
        <strong>{{ current.outcome }}</strong>
        <p v-if="current.uncertain">Check the server before repeating this change. It could create a duplicate.</p>
        <dl>
          <template v-if="current.source">
            <dt>Source</dt>
            <dd>{{ current.source.label }}</dd>
          </template>
          <dt>When</dt>
          <dd>{{ current.when }}</dd>
          <dt>Server</dt>
          <dd>{{ current.server }}</dd>
          <dt>Time</dt>
          <dd>{{ current.elapsed }}</dd>
          <dt>Size</dt>
          <dd>{{ current.size }}</dd>
        </dl>
        <p v-if="current.source" class="hint">
          The number is the request’s position in its project at the time. Other projects can use the same number.
        </p>
        <p class="hint">
          The last 500 attempts stay on this computer as a summary. Names, addresses, headers and bodies are left out. A reply is
          only kept when you choose that under Expected.
        </p>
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
.api-history .branch {
  display: grid;
  gap: 0;
  overflow-wrap: anywhere;
}
.branch b {
  font-size: 12px;
}
.facts {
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
