<script setup lang="ts">
import SendTo from '@/components/work/SendTo.vue';
import { computed, ref, toRefs, useId } from 'vue';
import { call } from '@/lib/bridge';
import { readFailure } from './read';
import { percent, plainChart, type ChartState, type Aggregate, type Config } from './summary';
import ChartPatterns from './ChartPatterns.vue';
import NumberTile from './NumberTile.vue';
import { large } from './bigNumber';

const props = defineProps<{
  data: Aggregate;
  config: Config;
  title: string;
  /** What the numbers are, such as “Sum of Amount”. */
  what?: string;
  edit: boolean;
  /** What was chosen here. The panel keeps it while its numbers are read again. */
  state?: ChartState;
  handle?: string;
  name?: string;
}>();
const chart = ref<SVGSVGElement>(),
  message = ref('');
const { custom, style, palette, labels, group, against } = toRefs(props.state ?? plainChart());
const colours = computed(() =>
  palette.value === 0
    ? ['#12704d', '#d89627', '#bb5447', '#497db8', '#8454a7', '#258997']
    : ['#2350bd', '#7a57b9', '#d56937', '#247685', '#bd4582', '#778727'],
);
const tone = (i: number) => colours.value[i % colours.value.length]!;
const rows = computed(() => props.data.rows.filter((r) => r.total != null).slice(0, 12));
const x = computed(() => rows.value.map((r) => Number(r.label)));
const scatter = computed(() => x.value.every(Number.isFinite) && rows.value.every((r) => !!r.label.trim()));
const y = computed(() => rows.value.map((r) => r.total!));
const pie = computed(() => y.value.every((n) => n >= 0) && y.value.some((n) => n > 0));
const kind = computed(() => {
  // A filter can leave numbers that the chosen kind can't show.
  const possible = style.value !== 'Auto' && (style.value !== 'Pie' || pie.value) && (style.value !== 'Scatter' || scatter.value);
  return possible ? style.value : props.config.period === 'display' ? 'Bar' : 'Line';
});
const stacked = computed(
  () =>
    props.config.columns &&
    ['sum', 'count', 'share'].includes(props.config.calc) &&
    props.data.columns.length <= 6 &&
    rows.value.every((r) => r.values.every((n) => n == null || n >= 0)),
);
const low = computed(() => Math.min(0, ...y.value)),
  high = computed(() => Math.max(0, ...y.value));
const unit = (v: number) => (v - low.value) / (high.value - low.value || 1);
const px = (n: number) => 8 + unit(n) * 302;
const py = (n: number) => 176 - unit(n) * 130;
const points = computed(() =>
  y.value.map((n, i) => {
    const start = Math.min(...x.value);
    const at =
      kind.value === 'Scatter'
        ? (x.value[i]! - start) / (Math.max(...x.value) - start || 1)
        : i / Math.max(1, y.value.length - 1);
    return { x: 16 + at * 280, y: py(n) };
  }),
);
const path = computed(() => points.value.map((p) => p.x + ',' + p.y).join(' '));
const slices = computed(() => {
  const sum = y.value.reduce((a, b) => a + b, 0);
  let start = 0;
  return y.value.map((n) => {
    const value = (n * 100) / sum;
    const part = { value, start };
    start += value;
    return part;
  });
});
const groups = computed(() => props.data.rows.flatMap((r) => (r.total == null ? [] : [{ ...r, id: '=' + r.label }])));
const groupOf = (id: string) => groups.value.find((g) => g.id === id);
const figure = computed(() => {
  const g = groupOf(group.value),
    value = g ? g.total! : props.data.total,
    other = percent(props.config.calc) ? undefined : groupOf(against.value);
  return {
    name: custom.value || [props.what ?? props.title, g && (g.label || '(Empty)')].filter(Boolean).join(', '),
    value,
    ...(percent(props.config.calc) && value != null ? { text: large(value) + '%' } : {}),
    ...(other ? { other: { name: other.label || '(Empty)', value: other.total } } : {}),
  };
});
const tile = ref<InstanceType<typeof NumberTile>>();
const drawing = () => (kind.value === 'Number' ? (tile.value?.$el as SVGSVGElement | undefined) : chart.value);
const height = computed(() =>
  kind.value === 'Number'
    ? figure.value.other
      ? 148
      : 104
    : kind.value === 'Bar'
      ? rows.value.length * 36 + 34 + (stacked.value ? Math.ceil(props.data.columns.length / 3) * 20 : 0)
      : kind.value === 'Pie'
        ? Math.max(188, rows.value.length * 18 + 40)
        : 212,
);
const caption = computed(() => custom.value || props.title);
const id = useId();
const alt = ref('');
const description = computed(() => {
  const value = (n: number | null) => (n == null ? 'no value' : n.toLocaleString() + (percent(props.config.calc) ? '%' : ''));
  return rows.value
    .map((r) => {
      const figures =
        kind.value === 'Bar' && stacked.value
          ? r.values.map((v, j) => `${props.data.columns[j] || '(Empty)'} ${value(v)}`).join(', ')
          : value(r.total);
      return `${r.label || '(Empty)'}: ${figures}.`;
    })
    .join(' ');
});
const patterns = computed(() => {
  if (kind.value === 'Pie') return rows.value.map((_, i) => tone(i));
  if (kind.value === 'Bar' && stacked.value) return props.data.columns.map((_, i) => tone(i));
  return [];
});
const paint = (i: number) => `url(#${id}-${i})`;
async function picture() {
  const now = drawing();
  if (!now) throw Error();
  const node = now.cloneNode(true) as SVGSVGElement;
  node.setAttribute('color', '#17273a');
  const png = document.createElement('canvas');
  png.width = 960;
  png.height = height.value * 3;
  const pen = png.getContext('2d');
  if (!pen) throw Error();
  pen.fillStyle = '#fff';
  pen.fillRect(0, 0, png.width, png.height);
  const image = new Image();
  image.src = 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(new XMLSerializer().serializeToString(node));
  await image.decode();
  pen.drawImage(image, 0, 0, png.width, png.height);
  return png.toDataURL('image/png');
}
const types = ['Bar', 'Column', 'Area', 'Line', 'Pie', 'Scatter', 'Number'];
const miniature = computed(() =>
  y.value.map((n, i) => ({
    x: 6 + (i / (y.value.length - 1 || 1)) * 62,
    scatter: scatter.value
      ? 6 + ((x.value[i]! - Math.min(...x.value)) / (Math.max(...x.value) - Math.min(...x.value) || 1)) * 62
      : 6 + (i / (y.value.length - 1 || 1)) * 62,
    y: 36 - 30 * unit(n),
  })),
);
const line = computed(() => miniature.value.map((p) => p.x + ',' + p.y).join(' '));
const saving = ref(false);
async function saveExcel() {
  if (!props.handle || saving.value) return;
  saving.value = true;
  try {
    const choice = await call('pickSave', { name: (props.name ?? 'Summary').replace(/\.[^.]+$/, '') + '-chart.xlsx' });
    if (!choice) return;
    const stack = kind.value === 'Bar' && stacked.value;
    const series = stack
      ? props.data.columns
          .map((name, i) => ({ name, values: rows.value.map((r) => r.values[i] ?? null) }))
          .filter((s) => s.values.some((v) => v != null))
      : [{ name: caption.value, values: y.value }];
    const chart = {
      title: caption.value,
      kind: stack ? 'Stacked' : kind.value,
      labels: rows.value.map((r) => r.label),
      showLabels: labels.value,
      colours: colours.value,
      series,
    };
    await call('runTool', { kind: 'table.chart', handles: [props.handle], params: { chart }, saveGrant: choice.grant });
    message.value = 'Saved an editable Excel chart.';
  } catch (e) {
    message.value = readFailure(e);
  } finally {
    saving.value = false;
  }
}
async function save() {
  message.value = '';
  try {
    const now = drawing();
    if (!now) return;
    const output = now.cloneNode(true) as SVGSVGElement;
    output.setAttribute('color', '#17273a');
    const content = new XMLSerializer().serializeToString(output);
    const choice = await call('pickSave', { name: (props.name ?? 'Summary').replace(/\.[^.]+$/, '') + '-chart.svg' });
    if (!choice) return;
    await call('runTool', {
      kind: 'devtools.save',
      params: { tool: 'text', content },
      handles: props.handle ? [props.handle] : [],
      saveGrant: choice.grant,
    });
    message.value = 'Saved a chart picture.';
  } catch (e) {
    message.value = readFailure(e);
  }
}
</script>
<template>
  <div v-if="edit" class="options">
    <div class="chart-previews">
      <button
        type="button"
        class="btn"
        v-for="name in types"
        :key="name"
        :aria-pressed="kind === name"
        @click="style = name"
        :disabled="(name === 'Pie' && !pie) || (name === 'Scatter' && !scatter)"
        :title="
          name === 'Scatter' && !scatter ? 'Choose numeric row labels' : name === 'Pie' && !pie ? 'Choose positive values' : name
        "
      >
        <svg aria-hidden="true" viewBox="0 0 74 42" :fill="tone(0)">
          <template v-if="name === 'Bar'">
            <rect
              v-for="(pt, i) in miniature"
              :key="i"
              x="5"
              :y="4 + (i * 34) / y.length"
              :width="(36 - pt.y) * 2.1"
              :height="28 / y.length"
              rx="1"
            />
          </template>
          <template v-else-if="name === 'Column'">
            <rect
              v-for="(pt, i) in miniature"
              :key="i"
              :x="6 + (i * 64) / y.length"
              :y="pt.y"
              :width="52 / y.length"
              :height="36 - pt.y"
              rx="1"
            />
          </template>
          <template v-else-if="name === 'Pie' && pie">
            <circle
              v-for="(p, i) in slices"
              :key="i"
              fill="none"
              cx="37"
              cy="21"
              r="9"
              stroke-width="18"
              :stroke="tone(i)"
              pathLength="100"
              :stroke-dasharray="p.value + ' 100'"
              :stroke-dashoffset="-p.start"
            />
          </template>
          <template v-else-if="name === 'Scatter' && scatter">
            <circle v-for="(pt, i) in miniature" :key="i" :cx="pt.scatter" :cy="pt.y" r="2.5" />
          </template>
          <text v-else-if="name === 'Number'" x="37" y="29" text-anchor="middle" font-size="22" font-weight="600">42</text>
          <polyline
            v-else-if="name === 'Area' || name === 'Line'"
            :stroke="tone(0)"
            stroke-width="2"
            :fill="name === 'Area' ? tone(0) : 'none'"
            :points="name === 'Area' ? '6,36 ' + line + ' 68,36' : line"
          />
          <text v-else x="37" y="25" text-anchor="middle" fill="currentColor" font-size="10">
            {{ name === 'Pie' ? 'Positive' : 'Numeric' }}
          </text></svg
        >{{ name }}
      </button>
    </div>
    <label
      >Chart type<select class="select" v-model="style">
        <option>Auto</option>
        <option>Bar</option>
        <option>Column</option>
        <option>Line</option>
        <option>Area</option>
        <option v-if="pie">Pie</option>
        <option v-if="scatter">Scatter</option>
        <option value="Number">Large number</option>
      </select></label
    >
    <template v-if="kind === 'Number'">
      <label
        >Number<select class="select" v-model="group" aria-label="Number of">
          <option value="">Everything</option>
          <option v-for="g in groups" :key="g.id" :value="g.id">{{ g.label || '(Empty)' }}</option>
        </select></label
      >
      <label v-if="!percent(config.calc)"
        >Compare with<select class="select" v-model="against">
          <option value="">Nothing</option>
          <option v-for="g in groups" :key="g.id" :value="g.id" :disabled="g.id === group">{{ g.label || '(Empty)' }}</option>
        </select></label
      >
    </template>
    <label
      >Title<input class="input" v-model="custom" maxlength="80" :placeholder="kind === 'Number' ? figure.name : title"
    /></label>
    <label v-if="kind !== 'Number'"
      >Alt text for SVG<input class="input" v-model="alt" maxlength="255" aria-label="Alt text for SVG" :placeholder="caption"
    /></label>
    <div v-if="kind !== 'Number'" class="row">
      <label
        >Colours<select class="select" v-model="palette">
          <option :value="0">Green</option>
          <option :value="1">Blue</option>
        </select></label
      ><label><input type="checkbox" v-model="labels" /> Labels</label>
    </div>
  </div>
  <NumberTile v-if="kind === 'Number'" ref="tile" v-bind="figure" :accent="tone(0)" />
  <svg
    v-else
    ref="chart"
    role="img"
    :aria-label="alt.trim() || caption"
    :aria-describedby="id"
    :viewBox="'0 0 320 ' + height"
    width="320"
    :height="height"
    fill="currentColor"
    font-family="sans-serif"
    font-size="12"
  >
    <title>{{ alt.trim() || caption }}</title>
    <desc :id="id">{{ description }}</desc>
    <ChartPatterns v-if="patterns.length" :prefix="id" :colours="patterns" />
    <text x="8" y="18" font-weight="600" font-size="14">{{ caption.slice(0, 42) }}</text>
    <template v-if="kind === 'Bar'">
      <g v-for="(row, i) of rows" :key="i" :transform="'translate(0 ' + (36 + i * 36) + ')'">
        <text x="8">{{ (row.label || '(Empty)').slice(0, 23) }}</text>
        <text v-if="labels" x="310" text-anchor="end">{{ row.total?.toLocaleString() }}</text>
        <template v-if="stacked">
          <rect
            v-for="(value, j) of row.values"
            :key="j"
            :x="px(row.values.slice(0, j).reduce<number>((s, n) => s + (n ?? 0), 0))"
            y="6"
            rx="3"
            :width="Math.max(0, px(value ?? 0) - px(0) - 1)"
            height="14"
            :fill="paint(j)"
          >
            <title>{{ data.columns[j] }} · {{ value }}</title>
          </rect>
        </template>
        <rect
          v-else
          :x="Math.min(px(0), px(row.total!))"
          y="6"
          rx="3"
          :width="Math.abs(px(row.total!) - px(0))"
          height="14"
          :fill="tone(0)"
        />
      </g>
      <template v-if="stacked">
        <g
          v-for="(c, i) of data.columns"
          :key="i"
          :transform="'translate(' + (8 + (i % 3) * 104) + ' ' + (rows.length * 36 + 34 + 20 * Math.floor(i / 3)) + ')'"
        >
          <rect width="9" height="9" rx="2" :fill="paint(i)" />
          <text x="14" y="9">{{ (c || '(Empty)').slice(0, 12) }}</text>
        </g>
      </template>
    </template>
    <g v-else-if="kind === 'Pie' && pie">
      <g v-for="(part, i) of slices" :key="i">
        <circle
          cx="78"
          cy="106"
          r="34"
          fill="none"
          stroke-width="68"
          :stroke="paint(i)"
          pathLength="100"
          :stroke-dasharray="part.value + ' ' + (100 - part.value)"
          :stroke-dashoffset="25 - part.start"
        />
        <rect x="160" :y="32 + i * 18" width="10" height="10" :fill="paint(i)" />
        <text x="176" :y="41 + i * 18">{{ rows[i]!.label.slice(0, 12) }} {{ labels ? part.value.toFixed(1) + '%' : '' }}</text>
      </g>
    </g>
    <g v-else>
      <line x1="8" x2="312" :y1="py(0)" :y2="py(0)" stroke="currentColor" opacity=".5" />
      <polygon
        v-if="kind === 'Area'"
        :points="'16,' + py(0) + ' ' + path + ' ' + points.at(-1)?.x + ',' + py(0)"
        :fill="tone(0)"
        opacity=".18"
      />
      <polyline v-if="kind === 'Line' || kind === 'Area'" :points="path" :stroke="tone(0)" stroke-width="2" fill="none" />
      <g v-for="(p, i) of points" :key="i">
        <rect
          v-if="kind === 'Column'"
          :x="p.x - 8"
          :y="Math.min(py(0), p.y)"
          width="16"
          :height="Math.abs(py(0) - p.y)"
          :fill="tone(0)"
        />
        <circle v-else :cx="p.x" :cy="p.y" r="4" :fill="tone(0)">
          <title>{{ rows[i]!.label }} · {{ y[i] }}</title>
        </circle>
        <text
          v-if="labels && points.length <= 5"
          :x="p.x"
          :y="p.y - 9"
          :text-anchor="i === 0 ? 'start' : i === points.length - 1 ? 'end' : 'middle'"
        >
          {{ y[i]?.toLocaleString() }}
        </text>
      </g>
      <text x="10" y="202">{{ kind === 'Scatter' ? Math.min(...x) : rows[0]?.label.slice(0, 18) }}</text>
      <text x="310" y="202" text-anchor="end">{{ kind === 'Scatter' ? Math.max(...x) : rows.at(-1)?.label.slice(0, 18) }}</text>
    </g>
  </svg>
  <p v-if="data.rows.length > 12 && kind !== 'Number'" class="muted">Chart shows up to the first 12 groups with values.</p>
  <details v-if="kind !== 'Number' && description">
    <summary>Data summary</summary>
    <p>{{ description }}</p>
  </details>
  <p v-if="edit && kind !== 'Number'" class="hint">
    The SVG includes alt text, a data summary and any patterns. The copy for Excel does not include these.
  </p>
  <button v-if="edit" class="btn" @click="save">Save chart as SVG</button
  ><button
    class="btn"
    type="button"
    v-if="edit && handle && kind !== 'Number'"
    :disabled="saving || !rows.length"
    @click="saveExcel"
  >
    Save chart in Excel</button
  ><span role="status">{{ message }}</span>
  <p v-if="edit && kind === 'Number'" class="muted">
    Excel has no chart of this kind. Save it as a picture, or choose Insert → Large number… for cells that follow the sheet.
  </p>
  <SendTo
    v-if="edit && rows.length"
    :title="[kind === 'Number' ? figure.name : caption, name].filter(Boolean).join(' · ')"
    :picture="picture"
  />
</template>
<style scoped>
.chart-previews {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 4px;
}
.chart-previews button {
  height: auto;
  flex-direction: column;
  gap: 0;
  padding: 4px;
  min-width: 0;
  font-size: 12px;
}
.chart-previews button[aria-pressed='true'] {
  border-color: var(--action);
  background: var(--tint);
}
.chart-previews svg {
  width: 100%;
  margin: 0;
  height: 40px;
}
svg {
  display: block;
  width: 100%;
  height: auto;
  margin: 8px 0;
}
.options {
  display: grid;
  gap: 8px;
}
label {
  display: flex;
  gap: 8px;
  align-items: center;
}
.select,
.input {
  min-width: 0;
  flex: 1;
  font-size: 13px;
}
</style>
