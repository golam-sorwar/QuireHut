<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import SidePanel from '@/components/work/SidePanel.vue';
import AppIcon from '@/components/AppIcon.vue';
import { columnName } from '@/components/grid/grid';
import { area, colourful, kinds, parts, problem, type Look, type SheetChart } from './figure';
import { describe } from './FigureDrawing.vue';
/** Everything about one chart. Each change is taken at once and can be undone. */
const props = defineProps<{ chart: SheetChart; busy: boolean }>();
const emit = defineEmits<{ change: [look: Look]; remove: []; close: [] }>();
const look = computed(() => props.chart.look);
const cells = (l: Look) => columnName(l.firstColumn) + l.firstRow + ':' + columnName(l.lastColumn) + l.lastRow;
const range = ref(''),
  title = ref(''),
  xTitle = ref(''),
  yTitle = ref(''),
  error = ref('');
watch(
  () => [props.chart.id, look.value] as const,
  () => {
    const l = look.value;
    if (!l) return;
    range.value = cells(l);
    [title.value, xTitle.value, yTitle.value] = [l.title, l.xTitle, l.yTitle];
  },
  { immediate: true },
);
function put(change: Partial<Look>) {
  if (!look.value) return;
  const next = { ...look.value, ...change };
  error.value = problem(next);
  if (!error.value) emit('change', next);
}
function kind(name: Look['kind']) {
  // Points and slices have no trend or no axes, and a pie is not read without its names.
  put({
    kind: name,
    ...(name === 'Pie' ? { legend: true, trend: false, min: null, max: null, xTitle: '', yTitle: '' } : {}),
    ...(['Stacked', 'Area'].includes(name) ? { trend: false } : {}),
  });
}
function takeRange() {
  const found = area(range.value);
  if (!found) error.value = 'Enter cells such as A1:C9.';
  else put(found);
}
function limit(which: 'min' | 'max', event: Event) {
  const text = (event.target as HTMLInputElement).value.trim();
  const n = Number(text);
  if (text && !Number.isFinite(n)) error.value = 'Enter a number, or leave it empty.';
  else put({ [which]: text ? n : null });
}
const count = computed(() => (look.value ? parts(look.value, props.chart.data) : 0));
const colourAt = (i: number) => look.value?.colours[i % Math.max(1, look.value.colours.length)] ?? colourful[i % 8]!;
function paint(i: number, event: Event) {
  const colours = Array.from({ length: Math.max(count.value, 1) }, (_, j) => colourAt(j));
  colours[i] = (event.target as HTMLInputElement).value;
  put({ colours });
}
const partName = (i: number) =>
  (look.value?.kind === 'Pie' ? props.chart.data?.labels[i] : props.chart.data?.series[i]?.name) || 'Series ' + (i + 1);
const axes = computed(() => look.value?.kind !== 'Pie');
const line = computed(() => ['Column', 'Bar', 'Line', 'Scatter'].includes(look.value?.kind ?? ''));
</script>
<template>
  <SidePanel size="chart" title="Chart settings" @close="emit('close')">
    <details v-if="look && chart.data">
      <summary>Data summary</summary>
      <p>{{ describe(look, chart.data) }}</p>
      <p class="hint">The summary and patterns help you read the chart here. They aren’t added to the workbook.</p>
    </details>
    <div v-if="look && chart.own" class="stack">
      <div class="kinds" role="group" aria-label="Kind of chart">
        <button
          v-for="[name, words] in kinds"
          :key="name"
          type="button"
          class="btn quiet"
          :aria-pressed="look.kind === name"
          :disabled="busy"
          @click="kind(name)"
        >
          <svg viewBox="0 0 24 18" aria-hidden="true">
            <path v-if="name === 'Column'" d="M3 17V9h4v8zM10 17V3h4v14zM17 17V7h4v10z" />
            <path v-else-if="name === 'Bar'" d="M2 2h14v3.5H2zM2 7.5h19V11H2zM2 13h9v3.5H2z" />
            <path v-else-if="name === 'Stacked'" d="M4 17v-6h5v6zM4 10V6h5v4zM14 17V9h5v8zM14 8V2h5v6z" />
            <path v-else-if="name === 'Line'" class="open" d="M2 14l6-6 5 4 9-9" />
            <path v-else-if="name === 'Area'" d="M2 17v-4l6-6 5 4 9-8v14z" />
            <path v-else-if="name === 'Pie'" d="M11 2v8h8a8 8 0 1 1-8-8zM13.5 1a7 7 0 0 1 7 7h-7z" />
            <path v-else d="M4 13a2 2 0 1 0 .1 0zM9 7a2 2 0 1 0 .1 0zM14 9.500a2 2 0 1 0 .1 0zM19 2.500a2 2 0 1 0 .1 0z" /></svg
          >{{ words }}
        </button>
      </div>
      <label
        >Cells<input
          v-model="range"
          class="input"
          spellcheck="false"
          aria-label="Cells of the chart"
          :disabled="busy"
          @change="takeRange"
      /></label>
      <label class="check"
        ><input
          type="checkbox"
          :checked="look.names"
          :disabled="busy"
          @change="put({ names: ($event.target as HTMLInputElement).checked })"
        />{{ look.across ? 'First column has the names' : 'First row has the names' }}</label
      >
      <label class="check"
        ><input
          type="checkbox"
          :checked="look.labels"
          :disabled="busy"
          @change="put({ labels: ($event.target as HTMLInputElement).checked })"
        />{{ look.across ? 'First row has the labels' : 'First column has the labels' }}</label
      >
      <button
        type="button"
        class="btn"
        :disabled="busy"
        @click="put({ across: !look.across, names: look.labels, labels: look.names })"
      >
        <AppIcon name="retry" :size="16" />Swap rows and columns
      </button>
      <p v-if="error" role="alert" class="wrong">{{ error }}</p>
      <label
        >Title<input
          v-model="title"
          class="input"
          maxlength="255"
          aria-label="Chart title"
          :disabled="busy"
          @change="put({ title: title.trim() })"
      /></label>
      <template v-if="axes">
        <label
          >Name of the {{ look.kind === 'Bar' ? 'vertical' : 'horizontal' }} axis<input
            v-model="xTitle"
            class="input"
            maxlength="255"
            :disabled="busy"
            @change="put({ xTitle: xTitle.trim() })"
        /></label>
        <label
          >Name of the {{ look.kind === 'Bar' ? 'horizontal' : 'vertical' }} axis<input
            v-model="yTitle"
            class="input"
            maxlength="255"
            :disabled="busy"
            @change="put({ yTitle: yTitle.trim() })"
        /></label>
        <div class="pair">
          <label
            >Lowest value<input
              class="input"
              inputmode="decimal"
              placeholder="Automatic"
              :value="look.min ?? ''"
              :disabled="busy"
              @change="limit('min', $event)" /></label
          ><label
            >Highest value<input
              class="input"
              inputmode="decimal"
              placeholder="Automatic"
              :value="look.max ?? ''"
              :disabled="busy"
              @change="limit('max', $event)"
          /></label>
        </div>
      </template>
      <fieldset>
        <legend>Colours</legend>
        <label v-for="i in count" :key="i" class="check"
          ><input
            type="color"
            :value="colourAt(i - 1)"
            :aria-label="'Colour of ' + partName(i - 1)"
            :disabled="busy"
            @change="paint(i - 1, $event)"
          /><span class="clip">{{ partName(i - 1) }}</span></label
        >
        <button
          v-if="look.colours.some((c, i) => c !== colourful[i])"
          type="button"
          class="btn quiet"
          :disabled="busy"
          @click="put({ colours: colourful.slice(0, count) })"
        >
          Use the first colours again
        </button>
      </fieldset>
      <label class="check"
        ><input
          type="checkbox"
          :checked="look.values"
          :disabled="busy"
          @change="put({ values: ($event.target as HTMLInputElement).checked })"
        />Show values</label
      >
      <label class="check"
        ><input
          type="checkbox"
          :checked="look.legend"
          :disabled="busy"
          @change="put({ legend: ($event.target as HTMLInputElement).checked })"
        />Show legend</label
      >
      <label v-if="line" class="check"
        ><input
          type="checkbox"
          :checked="look.trend"
          :disabled="busy"
          @change="put({ trend: ($event.target as HTMLInputElement).checked })"
        />Show the trend</label
      >
      <button type="button" class="btn quiet" :disabled="busy" @click="emit('remove')">
        <AppIcon name="trash" :size="16" />Remove chart
      </button>
    </div>
    <div v-else class="stack">
      <p>This chart comes from another program. You can move it, resize it and remove it. Everything else stays as it is.</p>
      <button type="button" class="btn quiet" :disabled="busy" @click="emit('remove')">
        <AppIcon name="trash" :size="16" />Remove chart
      </button>
    </div>
  </SidePanel>
</template>
<style scoped>
.kinds {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(84px, 1fr));
  gap: 8px;
}
.kinds button {
  height: auto;
  flex-direction: column;
  gap: 4px;
  padding: 8px 4px;
  font-size: 12px;
  line-height: 1.25;
  white-space: normal;
  border: 1px solid var(--line);
}
.kinds button[aria-pressed='true'] {
  border-color: var(--action);
  background: var(--tint);
  color: var(--tint-ink);
}
.kinds svg {
  width: 28px;
  height: 21px;
  fill: currentColor;
}
.kinds .open {
  fill: none;
  stroke: currentColor;
  stroke-width: 2.5;
  stroke-linecap: round;
  stroke-linejoin: round;
}
.check {
  display: flex;
  align-items: center;
  gap: 8px;
}
.pair {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}
.pair .input {
  min-width: 0;
  width: 100%;
}
fieldset {
  display: grid;
  gap: 8px;
  min-width: 0;
  margin: 0;
  padding: 0;
  border: 0;
}
input[type='color'] {
  width: 32px;
  height: 24px;
  padding: 0;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: none;
}
.wrong {
  color: var(--danger);
}
</style>
