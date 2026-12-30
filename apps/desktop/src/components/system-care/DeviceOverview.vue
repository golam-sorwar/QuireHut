<script setup lang="ts">
import { computed } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { plural } from '@/lib/format';
import type { SystemCareContext, SystemCareRequest } from '@/lib/system-care/contract';
import { batteryFacts, unavailable, uptime, useDeviceReadings } from '@/lib/system-care/device';

const props = defineProps<{ context: SystemCareContext }>();
const emit = defineEmits<{ request: [request: SystemCareRequest] }>();
const { details, meters } = useDeviceReadings(
  () => props.context.snapshot,
  () => props.context.visible && !props.context.busy,
  'overview',
);
const missing = 'Not available';
const health = computed(() => {
  const d = details.value;
  const battery = batteryFacts(d);
  const parts = [
    battery?.capacity != null && `${battery.capacity}% capacity`,
    battery?.cycles != null && plural(battery.cycles, 'cycle'),
  ].filter(Boolean);
  return {
    disk: d?.diskHealth ?? missing,
    battery: parts.join(' · ') || battery?.condition || missing,
    heat: d?.cpuCelsius != null ? `${d.cpuCelsius} °C` : (d?.thermalPressure ?? missing),
  };
});
const tiles = computed(() => {
  const { cpu, memory, disk, power } = meters.value;
  return [
    { ...cpu, id: 'cpu', section: 'performance', caption: details.value?.cpuModel },
    {
      ...memory,
      id: 'memory',
      section: 'performance',
      label: memory.estimated ? 'Est. available RAM' : 'Available RAM',
      caption: memory.total ? 'of ' + memory.total : null,
    },
    { ...disk, id: 'disk', section: 'storage', caption: disk.total ? 'of ' + disk.total : null },
    {
      id: 'uptime',
      section: 'maintenance',
      label: 'Uptime',
      value: uptime(details.value?.uptimeSeconds),
      ratio: null,
      caption: power.value === unavailable ? null : power.value,
    },
  ] as const;
});
</script>

<template>
  <div
    v-if="context.visible && !context.busy && tiles.some((t) => t.value !== unavailable)"
    class="vitals"
    role="group"
    aria-label="Device readings"
    data-testid="sc-overview"
  >
    <button
      v-for="tile in tiles"
      :key="tile.id"
      type="button"
      class="tile"
      :data-testid="'sc-overview-' + tile.id"
      @click="emit('request', { type: 'navigate', section: tile.section })"
    >
      <span class="meter" aria-hidden="true">
        <svg v-if="tile.ratio !== null" viewBox="0 0 46 46" class="arc">
          <circle cx="23" cy="23" r="20" />
          <circle cx="23" cy="23" r="20" pathLength="100" :stroke-dasharray="tile.ratio + ' 100'" transform="rotate(-90 23 23)" />
        </svg>
        <svg
          viewBox="0 0 24 24"
          width="22"
          height="22"
          fill="none"
          stroke="currentColor"
          stroke-width="1.6"
          stroke-linecap="round"
          stroke-linejoin="round"
        >
          <path
            v-if="tile.id === 'cpu'"
            d="M6 5h12a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1ZM9 9h6v6H9ZM9 3v2m6-2v2M9 19v2m6-2v2M3 9h2m-2 6h2M19 9h2m-2 6h2"
          />
          <path v-else-if="tile.id === 'memory'" d="M3 6h18v10H3zM6 9v4m4-4v4m4-4v4m4-4v4M5 16v2m4-2v2m6-2v2m4-2v2" />
          <path
            v-else-if="tile.id === 'disk'"
            d="M3 13l3-7h12l3 7M4 13h16a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-4a1 1 0 0 1 1-1Zm3 3h.1m3 0h.1"
          />
          <path v-else d="M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 1 0 0-17ZM12 7v5l3 2" />
        </svg>
      </span>
      <span class="reading">
        <span>{{ tile.label }}</span>
        <span class="value" :class="{ small: tile.value.length > 10 }">{{ tile.value }}</span>
        <span v-if="tile.caption" class="clip" :title="tile.caption">{{ tile.caption }}</span>
      </span>
      <AppIcon name="chevron" :size="14" class="go" />
    </button>
    <p v-if="details" class="health-bar" data-testid="sc-health-summary">
      <span
        >Disk health · <strong>{{ health.disk }}</strong></span
      >
      <span
        >Battery wear · <strong>{{ health.battery }}</strong></span
      >
      <span
        >Heat · <strong>{{ health.heat }}</strong></span
      >
    </p>
  </div>
</template>

<style scoped>
.vitals {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 10px;
}
.health-bar {
  grid-column: 1 / -1;
  display: flex;
  flex-wrap: wrap;
  gap: 12px 20px;
  margin: 0;
  padding: 8px 14px;
  font-size: 12px;
  color: var(--muted);
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r);
}
.health-bar strong {
  color: var(--ink);
  font-weight: 550;
}
.tile {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  gap: 11px;
  align-items: center;
  text-align: left;
  min-height: 96px;
  padding: 12px clamp(12px, 1.4cqw, 20px);
  position: relative;
  border-radius: var(--r-l);
  background: var(--panel);
  border: 1px solid var(--line);
  box-shadow: var(--shadow-1);
  transition:
    border-color var(--fast),
    background var(--fast);
}
.tile:hover {
  border-color: var(--line-strong);
  background: color-mix(in srgb, var(--tint) 25%, var(--panel));
}
.meter {
  display: grid;
  position: relative;
  place-items: center;
  width: clamp(42px, 4.8cqw, 52px);
  aspect-ratio: 1;
  border-radius: 50%;
  color: var(--action);
  background: color-mix(in srgb, var(--tint) 70%, var(--panel));
}
.arc {
  position: absolute;
  inset: 0;
  width: 100%;
  fill: none;
  stroke: var(--line);
  stroke-width: 3;
}
.arc circle + circle {
  stroke: var(--action);
}
.reading {
  display: grid;
  gap: 4px;
  font-size: 12px;
  color: var(--muted);
  line-height: 1.28;
}
.reading :first-child {
  padding-right: 10px;
}
.value {
  font: 450 clamp(19px, 2.1cqw, 25px)/1.16 var(--display);
  letter-spacing: -0.03em;
  font-variant-numeric: tabular-nums;
  color: var(--ink);
}
.small {
  font-size: 15px;
}
.go {
  position: absolute;
  top: 12px;
  right: 8px;
  color: var(--muted);
}
.tile:hover .go {
  color: var(--action);
}
@container (max-width:895px) {
  .vitals {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .tile {
    min-height: 84px;
  }
}
@container (max-width:455px) {
  .vitals {
    grid-template-columns: minmax(0, 1fr);
  }
}
@media (min-height: 900px) {
  @container (min-width:1500px) {
    .vitals {
      gap: 16px;
    }
    .tile {
      min-height: 124px;
      padding-inline: 26px;
      gap: 18px;
    }
    .meter {
      width: 66px;
    }
    .reading {
      font-size: 14px;
    }
    .value {
      font-size: 30px;
    }
    .small {
      font-size: 18px;
    }
  }
}
@media (max-height: 740px) {
  @container (min-width:890px) {
    .tile {
      min-height: 74px;
      padding: 8px 11px;
    }
    .reading {
      gap: 2px;
    }
    .value {
      font-size: 18px;
    }
  }
}
</style>
