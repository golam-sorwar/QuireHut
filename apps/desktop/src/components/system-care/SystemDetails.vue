<script setup lang="ts">
import { computed, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import type { SystemCareSnapshot } from '@/lib/system-care/contract';
import { batteryFacts, memory, unavailable, uptime, useDeviceReadings } from '@/lib/system-care/device';

const props = defineProps<{ snapshot: SystemCareSnapshot | null }>();
const open = ref(false);
const { details, loading, sample, meters, refresh } = useDeviceReadings(
  () => props.snapshot,
  () => open.value,
  'dialog',
);

const pack = computed(() => batteryFacts(details.value));
const os = computed(() => {
  const platform = details.value?.platform ?? props.snapshot?.platform;
  const version = details.value?.osVersion;
  if (platform === 'macos') return version ? 'macOS ' + version : 'macOS';
  if (platform === 'windows') return version ? 'Windows · Build ' + version : 'Windows';
  if (platform === 'linux') return version ? 'Linux · Kernel ' + version : 'Linux';
  return unavailable;
});
</script>

<template>
  <button
    type="button"
    class="btn quiet device-btn"
    data-testid="sc-device"
    aria-label="Device info"
    title="Device info"
    @click="open = true"
  >
    <AppIcon name="desktop" :size="18" /><span>Device info</span>
  </button>
  <ModalDialog v-if="open" title="Device info" @close="open = false">
    <div class="identity" data-testid="sc-device-summary">
      <span class="machine"><AppIcon name="desktop" :size="34" /></span>
      <div>
        <h3>{{ os }}</h3>
        <p>{{ details?.cpuModel ?? (loading ? 'Reading processor…' : 'Processor unavailable') }}</p>
        <p v-if="details">
          {{ details.architecture }} build<span v-if="details.logicalProcessors">
            · {{ details.logicalProcessors }} logical CPUs available</span
          >
        </p>
      </div>
    </div>
    <div class="readings">
      <div v-for="item in meters" :key="item.label" class="reading">
        <span><AppIcon :name="item.icon" :size="16" />{{ item.label }}</span>
        <strong
          >{{ item.value }}<template v-if="item.total"> of {{ item.total }}</template></strong
        >
        <div v-if="item.ratio !== null" class="bar" aria-hidden="true"><div :style="{ width: item.ratio + '%' }" /></div>
      </div>
    </div>
    <div class="facts">
      <template v-if="pack">
        <span><AppIcon name="sliders" :size="16" />Battery condition</span>
        <span data-testid="sc-battery-health">{{ pack.condition ?? 'Not reported' }}</span>
        <span><AppIcon name="history" :size="16" />Charge cycles</span>
        <span data-testid="sc-battery-cycles">{{ pack.cycles?.toLocaleString() ?? 'Not reported' }}</span>
        <template v-if="pack.capacity !== null">
          <span><AppIcon name="layers" :size="16" />Full charge capacity</span>
          <span>{{ pack.capacity }}% of design</span>
        </template>
      </template>
      <template v-if="details?.thermalPressure">
        <span><AppIcon name="sliders" :size="16" />Thermal pressure</span><span>{{ details.thermalPressure }}</span>
      </template>
      <template v-if="details?.cpuCelsius != null">
        <span><AppIcon name="sliders" :size="16" />CPU temperature</span><span>{{ details.cpuCelsius }} °C</span>
      </template>
      <span><AppIcon name="history" :size="16" />Uptime</span><span>{{ uptime(details?.uptimeSeconds) }}</span>
      <span><AppIcon name="layers" :size="16" />Total memory</span
      ><span>{{ details?.totalMemoryMiB ? memory(details.totalMemoryMiB) : unavailable }}</span>
    </div>
    <p class="hint" v-if="details?.thermalPressure === 'High' || details?.thermalPressure === 'Critical'">
      Consider waiting before starting more work. Check again when your Mac cools down.
    </p>
    <div class="actions">
      <span role="status" class="stamp">{{
        loading ? 'Measuring…' : sample ? 'Checked ' + new Date(sample.observedAt).toLocaleTimeString() : 'Readings unavailable'
      }}</span>
      <button
        type="button"
        class="icon-btn"
        title="Refresh device info"
        aria-label="Refresh device info"
        :disabled="loading"
        @click="refresh"
      >
        <AppIcon name="retry" :size="17" />
      </button>
      <button type="button" class="btn primary" autofocus @click="open = false">Done</button>
    </div>
  </ModalDialog>
</template>

<style scoped>
.device-btn {
  font-weight: 450;
  gap: 6px;
  padding: 4px 8px;
}
.identity,
.machine,
.reading span,
.facts span {
  display: flex;
  align-items: center;
  gap: 7px;
}
.identity {
  padding: 16px;
  gap: 14px;
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  background: linear-gradient(115deg, var(--tint), var(--panel));
  overflow-wrap: anywhere;
}
.machine {
  flex: none;
  justify-content: center;
  width: 56px;
  height: 56px;
  border-radius: 16px;
  background: linear-gradient(150deg, color-mix(in srgb, var(--qh-mint) 62%, var(--qh-forest)), var(--qh-forest) 84%);
  color: white;
  box-shadow: var(--shadow-2);
}
.identity h3 {
  font: 500 19px/1.2 var(--display);
}
.identity p {
  font-size: 13px;
  margin-top: 3px;
  color: var(--muted);
}
.readings,
.facts {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
}
.reading {
  background: var(--canvas);
  padding: 12px;
  border-radius: var(--r);
  display: grid;
  align-content: start;
  gap: 8px;
}
.reading span,
.facts,
.stamp {
  font-size: 12px;
  line-height: 1.35;
  color: var(--muted);
}
.reading strong {
  font: 500 16px/1.3 var(--display);
  font-variant-numeric: tabular-nums;
}
.bar {
  height: 5px;
  border-radius: 5px;
  background: var(--line);
  overflow: hidden;
}
.bar div {
  height: 100%;
  background: linear-gradient(to right, var(--qh-forest), var(--qh-mint));
  border-radius: inherit;
}
.facts span:nth-child(even) {
  justify-content: end;
  color: var(--ink);
  font-size: 14px;
}
.stamp {
  margin-right: auto;
  align-self: center;
}
@container (max-width:800px) {
  .device-btn span {
    display: none;
  }
}
</style>
