<script lang="ts">
import { draw, kinds, number, tone, type Look, type Shown } from './figure';

export function describe(look: Look, data: Shown) {
  return data.series
    .map((s, i) => {
      const name = s.name || `Series ${i + 1}`;
      const values = s.values.filter((v, j): v is number => {
        if (v == null) return false;
        if (look.kind === 'Pie') return v > 0;
        return (
          look.kind !== 'Scatter' ||
          (data.places[j] != null && (look.min == null || v >= look.min) && (look.max == null || v <= look.max))
        );
      });
      if (!values.length) return `${name}: no values.`;
      if (values.length === 1) return `${name}: ${number(values[0]!)}.`;
      return `${name}: ${values.length} values, lowest ${number(Math.min(...values))}, highest ${number(Math.max(...values))}.`;
    })
    .join(' ');
}
</script>
<script setup lang="ts">
import { computed, ref, useId } from 'vue';
import ChartPatterns from './ChartPatterns.vue';
const props = defineProps<{ look: Look; data: Shown; width: number; height: number; descriptionId?: string }>();
const id = useId();
const description = computed(() => describe(props.look, props.data));
const count = computed(() => {
  if (props.look.kind !== 'Pie') return props.data.series.length;
  // Repeat whole palettes so later slices keep their chosen colours.
  const palette = props.look.colours.length || 8;
  return Math.min(props.data.series[0]?.values.length ?? 0, Math.floor(12 / palette) * palette);
});
const colours = computed(() => Array.from({ length: count.value }, (_, i) => tone(props.look, i)));
// The layout returns one paint per mark. Carry the series index through it so
// gaps and repeated colours never change the pattern assigned to a series.
const view = computed(() =>
  draw({ ...props.look, colours: colours.value.map((_, i) => String(i)) }, props.data, props.width, props.height),
);
const filled = computed(() => ['Column', 'Bar', 'Stacked', 'Pie'].includes(props.look.kind));
const fill = (key: string) => `url(#${id}-${key})`;
const dashes = [
  'none',
  '5 4',
  '1 4',
  '7 4 1 4',
  '12 4',
  '1 3 1 6',
  '8 3 3 3',
  '3 3 3 7',
  '2 2',
  '4 4',
  '1 5',
  '9 3',
  '2 3 6 3',
  '5 2 1 2 5 2',
  '14 2',
  '6 2 1 2 1 2',
];
const shapes = [
  'M-5 0a5 5 0 1 0 10 0a5 5 0 1 0 -10 0',
  'M-5 -5h10v10h-10Z',
  'M0 -6L6 5H-6Z',
  'M0 -6L6 0L0 6L-6 0Z',
  'M-2 -6h4v4h4v4h-4v4h-4v-4h-4v-4h4Z',
  'M-6 -5H6L0 6Z',
  'M-6 -3H6V3H-6Z',
  'M-3 -6H3V6H-3Z',
  'M-5 -5L5 5M5 -5L-5 5',
  'M0 -6v12',
  'M-5 -6L5 -6L0 0L5 6L-5 6Z',
  'M2 -5v10L-5 0Z',
  'M-5 -5h5v10h-5Z',
  'M-5 -5L5 5L5 -5L-5 5Z',
  'M0 -6L4.8 -1.9L3 4.8L-3 4.8L-4.8 -1.9Z',
  'M-3 -6h6v4h-6ZM-3 2h6v4h-6Z',
];
const words = computed(() => {
  const kind = kinds.find(([k]) => k === props.look.kind)![1];
  const names = props.data.series.map((s, i) => s.name || `Series ${i + 1}`);
  return [props.look.title, kind, names.join(', ')].filter(Boolean).join('. ');
});
const seen = ref<{ x: number; y: number; index?: number; text?: string }>();
function point(event: PointerEvent) {
  const box = (event.currentTarget as Element).getBoundingClientRect();
  const scale = box.width / props.width || 1;
  const x = (event.clientX - box.left) / scale,
    y = (event.clientY - box.top) / scale;
  const index = view.value.bands.findIndex((b) => x >= b.x && x < b.x + b.width && y >= b.y && y < b.y + b.height);
  if (index >= 0) return void (seen.value = { x, y, index });
  const text = (event.target as Element).getAttribute?.('data-tip');
  seen.value = text ? { x, y, text } : undefined;
}
const shape = ({ x, y, width: w, height: h, end }: (typeof view.value.bars)[number]) => {
  const r = Math.min(4, w / 2, h / 2),
    right = x + w,
    low = y + h;
  const corner = (on: boolean, to: string, around: string) => (on ? `Q${around} ${to}` : `L${around}L${to}`);
  const [a, b, c, d] = [
    end === 'top' || end === 'left',
    end === 'top' || end === 'right',
    end === 'bottom' || end === 'right',
    end === 'bottom' || end === 'left',
  ];
  return (
    `M${x} ${y + r}` +
    corner(a, `${x + r} ${y}`, `${x} ${y}`) +
    `L${right - r} ${y}` +
    corner(b, `${right} ${y + r}`, `${right} ${y}`) +
    `L${right} ${low - r}` +
    corner(c, `${right - r} ${low}`, `${right} ${low}`) +
    `L${x + r} ${low}` +
    corner(d, `${x} ${low - r}`, `${x} ${low}`) +
    'Z'
  );
};
const tip = computed(() => {
  const at = seen.value;
  if (!at) return;
  const side = at.x > props.width / 2 ? { right: props.width - at.x + 12 + 'px' } : { left: at.x + 12 + 'px' };
  const style = { ...side, top: Math.max(4, Math.min(props.height - 40, at.y - 10)) + 'px' };
  const i = at.index;
  if (i == null) return { style, title: at.text!, rows: [] };
  return {
    style,
    title: props.data.labels[i] || String(i + 1),
    rows: props.data.series.map((s, j) => ({
      name: s.name,
      colour: tone(props.look, j),
      value: s.values[i] == null ? '—' : number(s.values[i]),
    })),
  };
});
</script>
<template>
  <div class="figure" @pointermove="point" @pointerleave="seen = undefined">
    <svg
      role="img"
      :aria-label="words"
      :aria-describedby="descriptionId ?? id"
      :viewBox="`0 0 ${width} ${height}`"
      :width="width"
      :height="height"
    >
      <title>{{ words }}</title>
      <desc :id="descriptionId ?? id">{{ description }}</desc>
      <ChartPatterns v-if="filled" :prefix="id" :colours="colours" />
      <text v-if="look.title" x="14" y="24" class="title">{{ look.title }}</text>
      <line
        v-for="(l, i) in view.grid"
        :key="'g' + i"
        :x1="l.x1"
        :x2="l.x2"
        :y1="l.y1"
        :y2="l.y2"
        :class="l.base ? 'base' : 'rule'"
      />
      <line
        v-if="seen?.index != null && view.lines.length"
        class="base"
        :x1="view.bands[seen.index]!.x + view.bands[seen.index]!.width / 2"
        :x2="view.bands[seen.index]!.x + view.bands[seen.index]!.width / 2"
        :y1="view.plot.y"
        :y2="view.plot.y + view.plot.height"
      />
      <rect v-else-if="seen?.index != null" class="under" v-bind="view.bands[seen.index]" />
      <path v-for="(b, i) in view.bars" :key="'b' + i" :d="shape(b)" :fill="fill(b.colour)" />
      <template v-for="(l, i) in view.lines" :key="'l' + i">
        <path v-if="l.area" :d="l.area" :fill="colours[Number(l.colour)]" opacity=".14" />
        <path :d="l.path" class="line" :stroke="colours[Number(l.colour)]" :stroke-dasharray="dashes[Number(l.colour)]" />
      </template>
      <path v-for="(s, i) in view.slices" :key="'s' + i" :d="s.path" class="slice" :fill="fill(s.colour)" :data-tip="s.tip" />
      <path v-for="(t, i) in view.trends" :key="'t' + i" :d="t" class="trend" />
      <path
        v-for="(d, i) in view.dots"
        :key="'d' + i"
        :transform="`translate(${d.x} ${d.y})`"
        :d="shapes[Number(d.colour)]"
        class="slice"
        :fill="colours[Number(d.colour)]"
        :data-tip="d.tip || undefined"
      />
      <text
        v-for="(w, i) in view.words"
        :key="'w' + i"
        :x="w.x"
        :y="w.y"
        :text-anchor="w.anchor"
        :class="{
          onslice: look.kind === 'Pie',
          inside: look.kind === 'Stacked' && w.y < view.plot.y + view.plot.height && w.x > view.plot.x,
        }"
      >
        {{ w.text }}
      </text>
      <text v-if="view.titles.x != null" :x="view.titles.x" :y="view.titles.y" text-anchor="middle">
        {{ look.kind === 'Bar' ? look.yTitle : look.xTitle }}
      </text>
      <text v-if="view.titles.side != null" :transform="`translate(18 ${view.titles.side}) rotate(-90)`" text-anchor="middle">
        {{ look.kind === 'Bar' ? look.xTitle : look.yTitle }}
      </text>
      <g v-for="(l, i) in view.legend" :key="'k' + i">
        <rect v-if="filled" :x="l.x" :y="l.y - 9" width="10" height="10" rx="2" :fill="fill(l.colour)" />
        <path
          v-else-if="look.kind === 'Scatter'"
          :transform="`translate(${l.x + 5} ${l.y - 4})`"
          :d="shapes[i]"
          :fill="colours[i]"
        />
        <line
          v-else
          class="line"
          :x1="l.x - 5"
          :x2="l.x + 10"
          :y1="l.y - 4"
          :y2="l.y - 4"
          :stroke="colours[i]"
          :stroke-dasharray="dashes[i]"
        />
        <text :x="l.x + 15" :y="l.y">{{ l.text }}</text>
      </g>
    </svg>
    <div v-if="tip" class="tip" :style="tip.style" aria-hidden="true">
      <strong>{{ tip.title }}</strong>
      <span v-for="(r, i) in tip.rows" :key="i"
        ><i :style="{ background: r.colour }" /><b>{{ r.value }}</b
        >{{ r.name }}</span
      >
    </div>
  </div>
</template>
<style scoped>
.figure {
  --figure-1: #257de0;
  --figure-2: #f47230;
  --figure-3: #00b894;
  --figure-4: #f2a600;
  --figure-5: #ee7fac;
  --figure-6: #008a17;
  --figure-7: #6a4ce2;
  --figure-8: #ec4647;
  position: relative;
  color: var(--muted);
}
/* The same colours, each a step that is seen well on the dark sheet. */
:root[data-theme='dark'] .figure {
  --figure-1: #338ced;
  --figure-2: #e76624;
  --figure-3: #00a888;
  --figure-4: #d28e05;
  --figure-5: #e24d8b;
  --figure-6: #0aac23;
  --figure-7: #9887ef;
  --figure-8: #eb6263;
}
@media (prefers-color-scheme: dark) {
  :root[data-theme='system'] .figure,
  :root:not([data-theme]) .figure {
    --figure-1: #338ced;
    --figure-2: #e76624;
    --figure-3: #00a888;
    --figure-4: #d28e05;
    --figure-5: #e24d8b;
    --figure-6: #0aac23;
    --figure-7: #9887ef;
    --figure-8: #eb6263;
  }
}
svg {
  display: block;
  font-size: 12px;
  fill: currentColor;
  font-variant-numeric: tabular-nums;
}
.title {
  font-size: 14px;
  font-weight: 600;
  fill: var(--ink);
}
.rule {
  stroke: var(--line);
}
.base {
  stroke: var(--line-strong);
}
.under {
  fill: var(--ink);
  opacity: 0.05;
}
.line {
  fill: none;
  stroke-width: 2;
  stroke-linejoin: round;
  stroke-linecap: round;
}
.slice {
  stroke: var(--panel);
  stroke-width: 2;
}
.trend {
  fill: none;
  stroke: var(--muted);
  stroke-width: 1.5;
  stroke-dasharray: 6 4;
}
/* On a colour the words need an edge, whatever the colour is. */
.onslice,
.inside {
  fill: var(--ink);
  paint-order: stroke;
  stroke: var(--panel);
  stroke-width: 3px;
  stroke-linejoin: round;
}
.tip {
  position: absolute;
  z-index: 1;
  display: grid;
  gap: 2px;
  max-width: 60%;
  padding: 4px 12px;
  pointer-events: none;
  color: var(--muted);
  font-size: 12px;
  background: var(--raised);
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  box-shadow: var(--shadow-2);
}
.tip strong,
.tip b {
  color: var(--ink);
}
.tip span {
  display: flex;
  align-items: center;
  gap: 8px;
}
.tip i {
  width: 10px;
  height: 3px;
  border-radius: 2px;
}
</style>
