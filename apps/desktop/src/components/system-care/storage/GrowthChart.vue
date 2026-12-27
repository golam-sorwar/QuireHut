<script setup lang="ts">
import { computed, ref } from 'vue';
import type { Reading } from '@/lib/system-care/storage/model';
import { sizeLabel, sizeChange } from '@/lib/system-care/storage/model';
import { historyBars, type Metric } from '@/lib/system-care/storage/analytics';
import AppIcon from '@/components/AppIcon.vue';
const props = defineProps<{ history: Reading[] }>();
const metric = ref<Metric>('logical');
const bars = computed(() => historyBars(props.history, metric.value));
const time = (at: number) => new Date(at).toLocaleTimeString();
</script>
<template>
  <div class="trends" data-testid="sc-history-bars">
    <div class="care-actions">
      <AppIcon name="history" :size="18" /><span class="grow">This folder · last five checks</span>
      <div role="group" aria-label="Chart metric">
        <button class="btn quiet" type="button" :aria-pressed="metric === 'logical'" @click="metric = 'logical'">
          File size
        </button>
        <button class="btn quiet" type="button" :aria-pressed="metric === 'free'" @click="metric = 'free'">Free space</button>
      </div>
    </div>
    <ol>
      <li v-for="(bar, index) in bars" :key="index" class="num">
        <span :title="new Date(bar.at).toLocaleString()">{{ time(bar.at) }}</span>
        <div class="track" aria-hidden="true">
          <i v-if="bar.percent !== null" :class="{ partial: bar.partial }" :style="{ width: bar.percent + '%' }" />
        </div>
        <span>{{ sizeLabel(bar.value) }}</span>
        <span class="hint">{{ bar.partial ? 'Partial' : bar.change === null ? '' : sizeChange(bar.change) }}</span>
      </li>
    </ol>
    <p class="hint" v-if="bars.length === 1">Refresh after a change to compare the next reading.</p>
    <p class="hint" v-else-if="metric === 'free'">Other activity can affect the available space.</p>
  </div>
</template>
<style scoped>
.trends {
  display: grid;
  gap: 12px;
}
[aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
ol {
  display: grid;
  gap: 10px;
  padding: 0;
  margin: 0;
}
li {
  display: grid;
  grid-template-columns: 7.5rem minmax(38px, 1fr) 6rem 9rem;
  align-items: center;
  gap: 10px;
  font-size: 13px;
}
.track {
  height: 12px;
  border-radius: 4px;
  overflow: hidden;
  background: var(--line);
}
i {
  display: block;
  background: color-mix(in srgb, var(--qh-forest), var(--qh-mint) 62%);
  border-radius: 4px;
  height: 100%;
}
li:last-child i {
  background: var(--action);
}
li .track .partial {
  background: var(--qh-amber);
}
@container (max-width:560px) {
  li {
    grid-template-columns: 1fr 1fr;
  }
  .track {
    grid-row: 2;
    grid-column: 1/-1;
  }
  li .hint {
    grid-column: 1/-1;
  }
}
</style>
