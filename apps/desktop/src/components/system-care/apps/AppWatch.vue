<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import type { AppsInventory } from '@/bindings/AppsInventory';
import AppIcon from '@/components/AppIcon.vue';
import { call } from '@/lib/bridge';
import { plural } from '@/lib/format';
import { isRunning, tabs, working } from '@/lib/store';
import { compareInventory, type Finding } from '@/lib/system-care/apps/inventory';

const props = defineProps<{
  before: AppsInventory;
  after: AppsInventory | null;
  rows: Finding[];
  disabled: boolean;
}>();
const emit = defineEmits<{ reading: [value: AppsInventory] }>();
const categories = [
  { key: 'app', icon: 'apps', label: 'Apps' },
  { key: 'startup', icon: 'play', label: 'Login' },
  { key: 'background', icon: 'layers', label: 'Helpers' },
  { key: 'data', icon: 'folder', label: 'Data matches' },
] as const;
const changes = computed(() =>
  categories
    .map((kind) => {
      const matching = props.rows.filter((row) => row.source.kind === kind.key);
      return {
        ...kind,
        added: matching.filter((row) => row.change === 'Newly seen').length,
        gone: matching.filter((row) => row.change === 'No longer seen').length,
        changed: matching.filter((row) => row.change === 'Details changed').length,
        unknown: matching.filter((row) => row.change === 'Check coverage').length,
      };
    })
    .filter((kind) => kind.added || kind.gone || kind.changed || kind.unknown),
);
const busy = computed(() => props.disabled || working.value > 0 || tabs.some((tab) => isRunning(tab)));
const watching = ref(false);
const progress = ref(0);
const status = ref('');
let timer: ReturnType<typeof setInterval> | undefined;
let generation = 0;
const interval = 30_000;
const limit = 10;
function stop(message = '') {
  generation++;
  watching.value = false;
  status.value = message;
  clearInterval(timer);
  document.removeEventListener('visibilitychange', visibility);
}
function visibility() {
  if (document.hidden) stop('Watch stopped when this window was hidden.');
}
function start() {
  if (busy.value || document.hidden || watching.value) return;
  const epoch = ++generation;
  const started = Date.now();
  watching.value = true;
  status.value = '';
  progress.value = 0;
  let checking = false;
  document.addEventListener('visibilitychange', visibility);
  timer = setInterval(async () => {
    const elapsed = Date.now() - started;
    if (busy.value || document.hidden || elapsed < 0 || elapsed > interval * limit + 1000)
      return stop('Watch ended. You can compare again after setup.');
    if (checking) return;
    checking = true;
    try {
      const inventory = await call('careApps');
      if (epoch !== generation) return;
      if (busy.value || document.hidden) return stop('Watch stopped while QuireHut was busy.');
      progress.value++;
      if (inventory.observedAt <= props.before.observedAt) return stop('This reading was out of date. Start over.');
      const changed = compareInventory(inventory, props.before).some((row) => row.change && row.change !== 'Check coverage');
      emit('reading', inventory);
      if (changed) stop('A difference appeared. Compare again once setup finishes.');
      else if (progress.value >= limit) stop('Watch ended. No confirmed difference in the locations checked.');
    } catch {
      if (epoch === generation) stop('Could not read the app list. Your earlier comparison is unchanged.');
    } finally {
      checking = false;
    }
  }, interval);
}
watch(
  busy,
  (value) => {
    if (value && watching.value) stop('Watch stopped while QuireHut was busy.');
  },
  { flush: 'sync' },
);
watch(
  () => props.before,
  () => stop(),
  { flush: 'sync' },
);
onBeforeUnmount(() => stop());
</script>

<template>
  <section class="care-card watch">
    <div class="care-actions">
      <AppIcon name="history" :size="20" />
      <span class="grow">
        {{ watching ? plural(progress, 'check') + ' of ' + limit : 'Check every 30 seconds while this screen is open' }}
      </span>
      <button v-if="watching" type="button" class="btn" data-testid="sc-install-stop" @click="stop('Watch stopped.')">
        <AppIcon name="pause" :size="16" />Stop watching
      </button>
      <button v-else type="button" class="btn" data-testid="sc-install-watch" :disabled="busy" @click="start">
        <AppIcon name="play" :size="16" />Watch for up to 5 minutes
      </button>
    </div>
    <p v-if="watching || status" role="status" class="hint">
      {{ watching ? 'Stops at the first confirmed difference.' : status }}
    </p>
    <template v-if="after && changes.length">
      <p class="hint">
        {{ new Date(before.observedAt).toLocaleTimeString() }} → {{ new Date(after.observedAt).toLocaleTimeString() }}
      </p>
      <ul class="summary" aria-label="Differences by type">
        <li v-for="group in changes" :key="group.key">
          <div class="care-actions"><AppIcon :name="group.icon" :size="19" />{{ group.label }}</div>
          <span v-if="group.added">{{ group.added }} new</span>
          <span v-if="group.changed">{{ group.changed }} changed</span>
          <span v-if="group.gone">{{ group.gone }} no longer seen</span>
          <span v-if="group.unknown" class="hint">{{ group.unknown }} uncertain</span>
        </li>
      </ul>
    </template>
  </section>
</template>

<style scoped>
.watch,
.summary,
.summary li {
  display: grid;
  gap: 10px;
}
.summary {
  grid-template-columns: repeat(auto-fit, minmax(min(150px, 100%), 1fr));
  padding: 0;
  margin: 0;
  list-style: none;
}
.summary li {
  align-content: start;
  border-radius: 12px;
  padding: 12px;
  background: var(--tint);
  color: var(--tint-ink);
}
</style>
