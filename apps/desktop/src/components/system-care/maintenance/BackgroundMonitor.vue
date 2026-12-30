<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { CareMonitorSettings } from '@/bindings/CareMonitorSettings';
import type { CareMonitorReading } from '@/bindings/CareMonitorReading';
import AppIcon from '@/components/AppIcon.vue';
import { call } from '@/lib/bridge';
import { acceptMonitor, background as status, loadMonitor } from '@/lib/system-care/maintenance/background';
import { fallingSpace } from '@/lib/system-care/performance/moments';
import { bytes, plural } from '@/lib/format';
import { settings as preferences } from '@/lib/store';
import { grown } from '@/lib/system-care/maintenance/growth';

import WarningHistory from './WarningHistory.vue';
import { previewThresholds } from '@/lib/system-care/maintenance/history';

const emit = defineEmits<{ review: [task: 'space' | 'performance'] }>();
const props = defineProps<{ visible: boolean }>();
const editing = ref(false);
const busy = ref(false);
defineExpose({ busy });
const failed = ref(false);
const interval = ref(5);
const space = ref(true);
const cpu = ref(true);
const minimum = ref<number | ''>(2);
const maximum = ref<number | ''>(90);
const quiet = ref(false);
const mains = ref(false);
const weekly = ref(false);
const running = computed(() => status.value?.running === true);
const decline = computed(() => (props.visible ? fallingSpace(status.value, Date.now()) : null));
const latest = computed(() => status.value?.history[0]);
const growth = computed(() => grown(preferences.careTotals));
const forecast = computed(() => {
  const f = status.value?.forecast;
  if (!f) return '';
  if (f.dailyBytes == null)
    return `An estimate of when your home drive fills needs four readings over at least two weeks. So far: ${f.readings}.`;
  if (!f.dailyBytes) return 'Free space on your home drive is not shrinking.';
  const pace = `Your home drive loses about ${bytes(f.dailyBytes)} a day.`;
  return f.days == null
    ? `${pace} It would not fill within two years. This is an estimate.`
    : `${pace} It may be full in about ${plural(f.days, 'day')}. This is an estimate.`;
});
const waits: Record<string, string> = {
  work: 'jobs to finish',
  quiet: 'the end of quiet hours',
  power: 'a charger',
  space: 'a reading of your drive',
  start: 'the first few minutes to pass',
  clock: 'your clock to run steadily',
};
const options = computed<CareMonitorSettings | null>(() => {
  if (!space.value && !cpu.value && !weekly.value) return null;
  if (space.value && (!Number.isInteger(minimum.value) || !minimum.value || minimum.value < 1 || minimum.value > 16_384))
    return null;
  if (cpu.value && (!Number.isInteger(maximum.value) || !maximum.value || maximum.value < 10 || maximum.value > 100)) return null;
  return {
    enabled: true,
    intervalMinutes: interval.value,
    minimumGiB: space.value ? Number(minimum.value) : 0,
    cpuPercent: cpu.value ? Number(maximum.value) : 0,
    mainsOnly: mains.value,
    quiet: quiet.value,
    ...(weekly.value ? { weekly: true } : {}),
  };
});

const preview = computed(() =>
  status.value && options.value ? previewThresholds(status.value.history, status.value.settings, options.value) : [],
);
function edit() {
  const values = status.value?.settings;
  if (!values) return;
  interval.value = values.intervalMinutes;
  space.value = values.minimumGiB > 0;
  cpu.value = values.cpuPercent > 0;
  minimum.value = values.minimumGiB || 2;
  maximum.value = values.cpuPercent || 90;
  mains.value = values.mainsOnly;
  quiet.value = values.quiet;
  weekly.value = !!values.weekly;
  editing.value = true;
}
watch(
  () => props.visible,
  (visible) => {
    if (!visible) editing.value = false;
  },
);

function useDefaults() {
  if (busy.value || !props.visible || !status.value || running.value || status.value.error || status.value.settings.enabled)
    return;
  space.value = cpu.value = true;
  minimum.value = 2;
  maximum.value = 90;
  interval.value = 5;
  quiet.value = mains.value = false;
  void apply(true);
}
async function apply(enable: boolean) {
  if (!props.visible || busy.value || !status.value) return;
  const settings = enable ? options.value : { ...status.value.settings, enabled: false };
  if (!settings) return;
  failed.value = false;
  busy.value = true;
  try {
    acceptMonitor(await call('careSetMonitor', { settings }));
    editing.value = false;
  } catch {
    failed.value = true;
    await loadMonitor();
  } finally {
    busy.value = false;
  }
}

function summary(reading: CareMonitorReading) {
  const settings = status.value?.settings;
  if (reading.reason === 'quiet') return 'Waiting for quiet hours to end';
  if (reading.reason === 'work') return 'Waiting for active jobs';
  if (reading.reason === 'power') return 'Waiting for confirmed external power';
  const readings = [];
  // Often both folders are on one drive. Its space is shown once.
  if (!reading.oneDrive && (settings?.minimumGiB || reading.free != null))
    readings.push('Temporary drive ' + (reading.free == null ? 'unavailable' : bytes(reading.free) + ' free'));
  readings.push('Home drive ' + (reading.homeFree == null ? 'unavailable' : bytes(reading.homeFree) + ' free'));
  if (settings?.cpuPercent) readings.push(reading.cpu == null ? 'CPU pending or unavailable' : reading.cpu + '% CPU');
  return readings.join(' · ');
}
</script>

<template>
  <section class="care-card monitor" data-testid="sc-background">
    <div class="care-actions">
      <AppIcon name="desktop" :size="19" />
      <h3 class="grow">Background checks</h3>
      <span class="badge" :class="{ good: running }" data-testid="sc-background-state">{{
        running ? 'On' : status ? 'Off' : 'Unknown'
      }}</span>
      <button v-if="!status" type="button" class="btn" :disabled="!visible" @click="loadMonitor()">
        <AppIcon name="retry" :size="16" />Check status
      </button>
      <template v-else>
        <button
          v-if="!editing"
          type="button"
          class="btn"
          :class="{ quiet: !running }"
          data-testid="sc-background-edit"
          :disabled="!visible || busy"
          @click="edit"
        >
          <AppIcon name="sliders" :size="16" />Adjust
        </button>
        <button
          v-if="running || status.settings.enabled || status.error"
          type="button"
          class="btn"
          data-testid="sc-background-stop"
          :disabled="!visible || busy"
          @click="apply(false)"
        >
          <AppIcon name="pause" :size="16" />{{ running ? 'Turn off' : 'Save as off' }}
        </button>
      </template>
    </div>
    <div v-if="status && !editing && !running && !status.settings.enabled && !status.error" class="care-actions">
      <span class="hint grow">Every 5 minutes while open · Warn below 2 GiB free or at 90% processor use.</span>
      <button type="button" class="btn primary" data-testid="sc-warnings-on" :disabled="busy || !visible" @click="useDefaults">
        Turn on warnings
      </button>
    </div>
    <div v-if="decline" role="status" class="care-note" data-testid="sc-filling-fast">
      <h3>Space fell quickly</h3>
      <p>
        {{ bytes(decline.lost) }} less free for temporary work in about {{ decline.minutes }} min, up to
        {{ new Date(decline.at).toLocaleTimeString() }}.
      </p>
      <p class="hint">A change of drive can affect these readings. The monitor cannot tell which files grew.</p>
      <button type="button" class="btn" @click="emit('review', 'space')">Review available space</button>
    </div>
    <p v-if="status?.error" role="alert" class="note warn">
      Monitoring stopped. Check write access and save again before quitting. Earlier settings may return.
    </p>
    <p v-else-if="failed" role="alert" class="note warn">
      The change could not be confirmed. Check the current setting and try again.
    </p>
    <p v-if="!running || editing" class="hint">
      Watch for low space or high CPU use, even when minimized. Checks resume when you reopen QuireHut and replace reminders on
      this screen. Checks also include available memory and power for the tray menu when supported.
    </p>
    <div v-if="status && editing" class="stack">
      <div class="options">
        <label class="field"
          ><span class="label">Check every</span>
          <select v-model="interval" class="select" :disabled="busy" data-testid="sc-background-frequency">
            <option v-for="n in [1, 5, 15, 30, 60]" :key="n" :value="n">{{ n }} {{ n === 1 ? 'minute' : 'minutes' }}</option>
          </select>
        </label>
        <div class="field">
          <label class="row"
            ><input type="checkbox" v-model="space" :disabled="busy" data-testid="sc-background-disk" />Free space below</label
          >
          <div class="row">
            <input
              type="number"
              class="input"
              min="1"
              max="16384"
              step="1"
              aria-label="Minimum free space in GiB"
              v-model="minimum"
              :disabled="!space || busy"
              data-testid="sc-background-minimum"
            />
            GiB
          </div>
        </div>
        <div class="field">
          <label class="row"
            ><input type="checkbox" v-model="cpu" :disabled="busy" data-testid="sc-background-cpu" />CPU use at or above</label
          >
          <div class="row">
            <input
              type="number"
              class="input"
              min="10"
              max="100"
              step="1"
              aria-label="CPU threshold in percent"
              v-model="maximum"
              :disabled="!cpu || busy"
              data-testid="sc-background-maximum"
            />
            %
          </div>
        </div>
      </div>
      <div class="care-actions">
        <label class="row"
          ><input v-model="weekly" type="checkbox" :disabled="busy" data-testid="sc-background-weekly" />Weekly check with a
          system message</label
        >
        <label class="row"><input v-model="quiet" type="checkbox" :disabled="busy" />Pause 22:00–07:00 local</label>
        <label class="row"><input v-model="mains" type="checkbox" :disabled="busy" />External power only</label>
      </div>
      <p v-if="!options" class="hint" role="status">Choose a check. Use whole numbers from 1 to 16,384 GiB or 10 to 100% CPU.</p>
      <section v-if="preview.length" class="care-note" data-testid="sc-threshold-preview">
        <h3>With these thresholds</h3>
        <p v-for="p in preview" :key="p.label" class="num">{{ p.label }} · {{ p.hits }} of {{ p.total }} earlier readings</p>
        <p class="hint">Uses the previous schedule. Individual readings may not trigger a warning.</p>
      </section>
      <p class="hint">
        Checks wait for jobs to finish. Changing or stopping checks clears recent readings. The weekly check also waits for a
        charger and for daytime. It saves its time and the free space of your home drive, until you turn it or all checks off.
      </p>
      <div class="care-actions">
        <button
          type="button"
          class="btn primary"
          data-testid="sc-background-enable"
          :disabled="!visible || busy || !options"
          @click="apply(true)"
        >
          <AppIcon name="check" :size="16" />{{ running ? 'Save changes' : 'Enable background checks' }}
        </button>
        <button type="button" class="btn quiet" :disabled="busy" @click="editing = false">Cancel</button>
      </div>
    </div>
    <div v-if="latest" class="care-actions" data-testid="sc-background-latest">
      <AppIcon name="history" :size="17" />
      <span class="grow">{{ summary(latest) }}</span>
      <span class="hint">{{ new Date(latest.at).toLocaleTimeString() }}</span>
    </div>
    <template v-if="status && running">
      <div class="care-actions hint">
        <span>{{ status.settings.intervalMinutes }} min</span>
        <span v-if="status.settings.minimumGiB">Below {{ status.settings.minimumGiB }} GiB</span>
        <span v-if="status.settings.cpuPercent">CPU ≥ {{ status.settings.cpuPercent }}%</span>
        <span v-if="status.settings.weekly" data-testid="sc-weekly-state"
          >Weekly check ·
          {{
            status.weeklyWait
              ? 'waits for ' + (waits[status.weeklyWait] ?? 'a reading')
              : status.lastWeeklyAt
                ? 'last on ' + new Date(status.lastWeeklyAt).toLocaleDateString()
                : 'on'
          }}</span
        >
        <span v-if="status.settings.quiet">Quiet 22:00–07:00</span>
        <span v-if="status.settings.mainsOnly">External power only</span>
      </div>
      <div v-if="forecast || growth.length" class="care-note" data-testid="sc-drive-forecast">
        <p v-if="forecast">{{ forecast }}</p>
        <p v-for="part in growth" :key="part.label">
          {{ part.label }} grew by {{ bytes(part.bytes) }} since {{ new Date(part.since).toLocaleDateString() }}.
        </p>
      </div>
      <div
        v-if="status.lowSpace || status.homeLowSpace || status.highCpu"
        class="care-actions note warn"
        data-testid="sc-background-warning"
      >
        <AppIcon name="warning" :size="18" />
        <span v-if="status.lowSpace">Low temporary space</span>
        <span v-if="status.homeLowSpace">Low space on your home drive</span>
        <span v-if="status.highCpu">High CPU use</span>
        <span
          v-if="
            latest?.reason !== 'checked' ||
            (status.lowSpace && latest?.free == null) ||
            (status.homeLowSpace && latest?.homeFree == null) ||
            (status.highCpu && latest?.cpu == null)
          "
          >Last confirmed earlier</span
        >
      </div>
      <p v-if="!latest" class="hint">Waiting for the first check.</p>
      <WarningHistory v-if="latest && !editing" :status="status" @review="emit('review', $event)" />
      <details>
        <summary>Recent checks · {{ status.history.length }}</summary>
        <p class="hint">
          Two consecutive readings raise or clear a warning. A full drive warns immediately. CPU uses the time between checks.
          Only the last 20 readings stay in memory.
        </p>
        <ul class="care-list scroll">
          <li v-for="(sample, index) in status.history" :key="index">
            <span class="grow">{{ summary(sample) }}</span>
            <span class="hint">{{ new Date(sample.at).toLocaleString() }}</span>
          </li>
        </ul>
      </details>
    </template>
  </section>
</template>

<style scoped>
.monitor :deep(svg),
summary {
  color: var(--action);
}
.monitor .primary :deep(svg) {
  color: inherit;
}
.options {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(160px, 100%), 1fr));
  gap: 16px;
  align-items: end;
}
.options .field,
.options input {
  min-width: 0;
}
.options input[type='number'] {
  flex: 1;
}
.options .row {
  gap: 6px;
}
summary {
  cursor: pointer;
}
details[open] summary {
  margin-bottom: 8px;
}
.care-list {
  max-height: 200px;
}
</style>
