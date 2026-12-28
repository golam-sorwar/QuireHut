<script setup lang="ts">
import { computed, ref } from 'vue';
import { draw, kinds, number, tone, type Look, type Shown } from './figure';
/** A chart of the sheet. Its table is the sheet itself, so the picture only names what it shows. */
const props = defineProps<{ look: Look; data: Shown; width: number; height: number }>();
const view = computed(() => draw(props.look, props.data, props.width, props.height));
const words = computed(() => {
  const kind = kinds.find(([k]) => k === props.look.kind)![1];
  const names = props.data.series.map((s) => s.name).filter(Boolean);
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
    <svg role="img" :aria-label="words" :viewBox="`0 0 ${width} ${height}`" :width="width" :height="height">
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
      <path v-for="(b, i) in view.bars" :key="'b' + i" :d="shape(b)" :style="{ fill: b.colour }" />
      <template v-for="(l, i) in view.lines" :key="'l' + i">
        <path v-if="l.area" :d="l.area" :style="{ fill: l.colour }" opacity=".14" />
        <path :d="l.path" class="line" :style="{ stroke: l.colour }" />
      </template>
      <path
        v-for="(s, i) in view.slices"
        :key="'s' + i"
        :d="s.path"
        class="slice"
        :style="{ fill: s.colour }"
        :data-tip="s.tip"
      />
      <path v-for="(t, i) in view.trends" :key="'t' + i" :d="t" class="trend" />
      <circle
        v-for="(d, i) in view.dots"
        :key="'d' + i"
        :cx="d.x"
        :cy="d.y"
        r="5"
        class="slice"
        :style="{ fill: d.colour }"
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
        <rect :x="l.x" :y="l.y - 9" width="10" height="10" rx="2" :style="{ fill: l.colour }" />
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
  font-size: 11px;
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
  padding: 6px 10px;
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
  gap: 6px;
}
.tip i {
  width: 10px;
  height: 3px;
  border-radius: 2px;
}
</style>
