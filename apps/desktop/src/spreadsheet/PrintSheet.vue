<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, useId, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import PageBreaks from './PageBreaks.vue';
import { papers, plainPage, type Page } from './aside';
import {
  chartPart,
  dividedIn,
  measure,
  pagesOf,
  paperOf,
  plan,
  printSheet,
  remarkPart,
  sheetPage,
  startingPage,
  type Part,
  type PrintData,
} from './pages';
import type { PaperSheet, Scope } from './paper';
import { leftOut, nothing, together } from './leftOut';
/** Shows the pages as they will be printed. The settings can be kept with an Excel workbook. */
const props = defineProps<{
  /** What the workbook says about its page. */
  page?: Page | null | undefined;
  address: string;
  /** The name of the sheet on the screen, and whether there are others. */
  sheet?: string;
  several?: boolean;
  /** Whether the page can be written into the workbook. */
  keeps: boolean;
  busy: boolean;
  /** Reads the selection, the whole sheet, the area of the file or all sheets. */
  read: (scope: Scope) => Promise<PaperSheet[]>;
  keep: (page: Page) => Promise<boolean>;
}>();
const emit = defineEmits<{ close: [] }>();
const omissions = useId();
const page = ref<Page>(props.page ? (JSON.parse(JSON.stringify(props.page)) as Page) : plainPage());
const scope = ref<Scope>(props.page?.area ? 'area' : props.address.includes(':') ? 'selection' : 'sheet'),
  repeat = ref(!!props.page?.titleRows),
  repeatColumns = ref(!!props.page?.titleColumns),
  breaking = ref(false),
  most = ref(0),
  shown = ref(0),
  error = ref(''),
  kept = ref(false),
  working = ref(true);
/** The sheets with the height of their rows. The settings are those of the one on the screen. */
const sheets = shallowRef<{ data: PrintData; page: Page | null; heights: number[] }[]>([]);
const own = computed(() => sheets.value.find((s) => !s.page));
/** The first rows and columns repeat only when that was asked for. */
const repeated = (data: PrintData, rows: boolean, columns: boolean, atMost = 0): PrintData => ({
  ...data,
  titleRows: rows ? data.titleRows : [],
  titleColumns: columns ? data.titleColumns : [],
  most: atMost,
});
/** The sheet in small shows only the charts that are printed there. */
const onSheet = computed(() => ({
  ...used.value!,
  charts: (used.value!.charts ?? []).filter((c) => places.value[c.key] === 'cells'),
}));
const used = computed(() => own.value && repeated(own.value.data, repeat.value, repeatColumns.value, limit.value));
const limit = computed(() => (Number.isInteger(most.value) && most.value >= 0 && most.value <= 10000 ? most.value : undefined));
const wrong = computed(() => {
  const [w, h] = paperOf(page.value),
    [top, right, bottom, left] = page.value.margins;
  if (page.value.margins.some((m) => typeof m !== 'number' || !(m >= 0)) || left + right > w - 10 || top + bottom > h - 10)
    return 'Choose smaller margins.';
  if (!(page.value.scale >= 10 && page.value.scale <= 400)) return 'Choose a size from 10 to 400%.';
  const { first: number, fit } = page.value;
  if (number !== null && !(Number.isInteger(number) && number >= 0 && number <= 32767))
    return 'Choose a first page number from 0 to 32,767.';
  if (fit && !(fit.every((n) => Number.isInteger(n) && n >= 0 && n <= 1000) && fit[0] + fit[1] > 0))
    return 'Choose up to 1,000 pages across and down.';
  return limit.value === undefined ? 'Choose a whole number of rows between 0 and 10,000.' : '';
});
/** Where a chart is printed, when it is not where it stands on the sheet. */
const places = ref<Record<string, 'cells' | 'page' | 'none'>>({});
const charts = computed(() => sheets.value.flatMap((s) => s.data.charts ?? []));
const parts = computed<Part[]>(() => {
  if (wrong.value) return [];
  return sheets.value.flatMap((s) => {
    const data = s.page ? repeated(s.data, !!s.page.titleRows, !!s.page.titleColumns) : used.value!;
    if (!data.rows.length) return [];
    const now = s.page ?? page.value,
      remarks = remarkPart(data, now);
    const all = data.charts ?? [],
      cells = { ...data, charts: all.filter((c) => places.value[c.key] === 'cells') };
    const alone = all.filter((c) => places.value[c.key] === 'page').map((c) => chartPart(data, now, c));
    return [{ data: cells, page: now, plan: plan(cells, now, s.heights) }, ...alone, ...(remarks ? [remarks] : [])];
  });
});
const pages = computed(() => pagesOf(parts.value));
const cutCharts = computed(() => parts.value.flatMap(dividedIn).map((c) => `“${c.name}”`));
const missing = computed(() => {
  const from = 'this preview and the printed pages';
  // What lies on the sheets of such a file is not counted.
  if (sheets.value.some((s) => /\.ods$/i.test(s.data.file))) return `Pictures and charts are left out of ${from}.`;
  return leftOut(together(sheets.value.map((s) => s.data.left ?? nothing())), from);
});
const size = computed({
  get: () => {
    if (page.value.fit) return { '1,0': 'width', '0,1': 'height', '1,1': 'page' }[page.value.fit.join()] ?? 'pages';
    return page.value.scale === 100 ? 'full' : 'own';
  },
  set: (to: string) => {
    const fits: Record<string, [number, number]> = { width: [1, 0], height: [0, 1], page: [1, 1], pages: [1, 2] };
    page.value.fit = fits[to] ?? null;
    page.value.scale = to === 'own' ? 90 : 100;
  },
});
const margins = {
  narrow: [6.4, 6.4, 6.4, 6.4],
  normal: [19.1, 17.8, 19.1, 17.8],
  wide: [25.4, 25.4, 25.4, 25.4],
} as const;
const margin = computed({
  get: () => Object.entries(margins).find(([, m]) => m.every((v, i) => Math.abs(v - page.value.margins[i]!) < 0.2))?.[0] ?? 'own',
  set: (to: string) => {
    if (to in margins) page.value.margins = [...margins[to as keyof typeof margins]];
    else page.value.margins = [15, 15, 15, 15];
  },
});
const view = useTemplateRef<HTMLElement>('view');
let ticket = 0,
  first = true;
async function load() {
  const id = ++ticket;
  working.value = true;
  error.value = '';
  try {
    const next = await props.read(scope.value);
    if (id !== ticket) return;
    for (const chart of next.flatMap((s) => s.data.charts ?? [])) places.value[chart.key] ??= 'cells';
    sheets.value = next.map((s) => {
      const heights = measure(s.data, page.value);
      const other = next.length > 1 && s.data.sheet !== props.sheet;
      return { data: s.data, heights, page: other ? startingPage(s.data, s.page, heights) : null };
    });
    shown.value = 0;
    if (first && !props.page && own.value) page.value = startingPage(used.value!, null, own.value.heights);
    first = false;
  } catch (e) {
    if (id !== ticket) return;
    sheets.value = [];
    error.value = e instanceof Error ? e.message : 'The cells could not be read.';
  } finally {
    if (id === ticket) working.value = false;
  }
}
let loading = Promise.resolve();
watch(scope, () => (loading = load()), { immediate: true });
function draw() {
  const host = view.value;
  if (!host) return;
  host.replaceChildren();
  shown.value = Math.max(0, Math.min(shown.value, pages.value.length - 1));
  const now = pages.value[shown.value];
  if (!now) return;
  const paper = host.appendChild(sheetPage(now.part, now.index, now.spot));
  // The band stands on the preview only. The printed page comes from the worker and keeps its own edge.
  if (now.part.plan.cut) {
    const edge = paper.appendChild(document.createElement('div'));
    edge.className = 'cut-edge';
    edge.title = 'A row or column is larger than the page. Its end will be missing.';
  }
  const [width, height] = paperOf(now.part.page).map((mm) => mm * (96 / 25.4)) as [number, number];
  const room = Math.min(((host.clientWidth || 424) - 24) / width, ((host.clientHeight || 504) - 24) / height, 1);
  Object.assign(paper.style, {
    transform: `translate(-50%, -50%) scale(${room})`,
    left: '50%',
    top: '50%',
    position: 'absolute',
  });
}
watch([pages, shown, breaking], draw, { flush: 'post' });
// A header does not change where a page ends, so the settings are watched too.
watch(page, draw, { flush: 'post', deep: true });
watch(page, () => (kept.value = false), { deep: true });
watch([repeat, repeatColumns], () => (kept.value = false));
let seen: ResizeObserver | undefined;
onMounted(() => {
  draw();
  if (typeof ResizeObserver !== 'undefined') (seen = new ResizeObserver(draw)).observe(view.value!);
});
onBeforeUnmount(() => {
  ticket++;
  seen?.disconnect();
});
async function print() {
  // Enter prints also while the rows are still being read.
  await loading;
  if (!pages.value.length || working.value) return;
  error.value = '';
  try {
    await printSheet(parts.value);
    emit('close');
  } catch (e) {
    error.value = e instanceof Error ? e.message : 'Printing did not start.';
  }
}
async function save() {
  // What is repeated is told by its first and last number in the file.
  const span = (on: boolean, saved: Page['titleRows'], at: number[], items: { source: number }[]): Page['titleRows'] =>
    !on ? null : (saved ?? (at.length ? [items[at[0]!]!.source, items[at.at(-1)!]!.source] : null));
  const { rows, columns, titleRows, titleColumns } = own.value!.data;
  kept.value = await props.keep({
    ...page.value,
    titleRows: span(repeat.value, page.value.titleRows, titleRows, rows),
    titleColumns: span(repeatColumns.value, page.value.titleColumns, titleColumns, columns),
  });
}
/** The texts that can be written, for the pages that have their own. */
const texts = computed(() =>
  (
    [
      ['header', 'Header', true],
      ['footer', 'Footer', true],
      ['firstHeader', 'Header of the first page', page.value.own[0]],
      ['firstFooter', 'Footer of the first page', page.value.own[0]],
      ['evenHeader', 'Header of even pages', page.value.own[1]],
      ['evenFooter', 'Footer of even pages', page.value.own[1]],
    ] as const
  ).filter((t) => t[2]),
);
const firstNumber = computed({
  get: () => page.value.first ?? '',
  set: (n: number | '') => (page.value.first = typeof n === 'number' ? n : null),
});
</script>
<template>
  <ModalDialog wide title="Print" @close="emit('close')">
    <form class="print" @submit.prevent="print">
      <div class="stack settings scroll">
        <label class="stack"
          >Print
          <select class="select" v-model="scope">
            <option value="selection">Selected cells · {{ address }}</option>
            <option value="sheet">The whole sheet</option>
            <option v-if="props.page?.area" value="area">The print area of this workbook</option>
            <option v-if="several" value="file">All sheets of the file</option>
          </select>
        </label>
        <p v-if="scope === 'file'" class="hint">
          Each sheet has its own page. Here you change the page of “{{ sheet }}”. Hidden sheets are left out.
        </p>
        <p v-if="props.page?.areaOther" class="hint">
          This workbook has a print area that can't be shown here. It stays in the file.
        </p>
        <div class="pair">
          <label class="stack"
            >Paper
            <select class="select" v-model="page.paper">
              <option v-if="page.paper === null" :value="null">As in the workbook</option>
              <option v-for="([label], id) in papers" :key="id" :value="id">{{ label }}</option>
            </select>
          </label>
          <label class="stack"
            >Direction
            <select class="select" v-model="page.landscape">
              <option :value="false">Upright</option>
              <option :value="true">Sideways</option>
            </select>
          </label>
        </div>
        <label class="stack"
          >Size
          <select class="select" v-model="size">
            <option value="full">As on the screen</option>
            <option value="width">All columns on one page</option>
            <option value="height">All rows on one page</option>
            <option value="page">Everything on one page</option>
            <option value="pages">Own number of pages</option>
            <option value="own">Own size</option>
          </select>
        </label>
        <label v-if="size === 'own'" class="stack"
          >Size in percent<input class="input" type="number" min="10" max="400" v-model.number="page.scale" />
        </label>
        <div v-if="size === 'pages'" class="pair">
          <label class="stack"
            >Pages across<input class="input" type="number" min="0" max="1000" v-model.number="page.fit![0]" />
          </label>
          <label class="stack"
            >Pages down<input class="input" type="number" min="0" max="1000" v-model.number="page.fit![1]" />
          </label>
        </div>
        <label class="stack"
          >Margins
          <select class="select" v-model="margin">
            <option value="narrow">Narrow</option>
            <option value="normal">Normal</option>
            <option value="wide">Wide</option>
            <option value="own">Own margins</option>
          </select>
        </label>
        <div v-if="margin === 'own'" class="pair">
          <label v-for="(side, i) in ['Top', 'Right', 'Bottom', 'Left']" :key="side" class="stack"
            >{{ side }} (mm)<input class="input" type="number" min="0" max="250" step="any" v-model.number="page.margins[i]" />
          </label>
        </div>
        <label class="row"
          ><input type="checkbox" v-model="repeat" :disabled="props.page?.titlesOther" /> Repeat the
          {{ (own?.data.titleRows.length ?? 0) > 1 ? 'heading rows' : 'heading row' }} on every page</label
        >
        <label class="row"
          ><input type="checkbox" v-model="repeatColumns" :disabled="props.page?.titlesOther" /> Repeat the
          {{ (own?.data.titleColumns.length ?? 0) > 1 ? 'first columns' : 'first column' }} on every page</label
        >
        <p v-if="props.page?.titlesOther" class="hint">
          This workbook repeats rows in a way that can't be shown here. That stays in the file.
        </p>
        <label class="row"><input type="checkbox" v-model="page.grid" /> Lines between cells</label>
        <label class="row"><input type="checkbox" v-model="page.headings" /> Row and column names</label>
        <label class="row"><input type="checkbox" v-model="page.centre[0]" /> In the middle from left to right</label>
        <label class="row"><input type="checkbox" v-model="page.centre[1]" /> In the middle from top to bottom</label>
        <label class="row"
          ><input
            type="checkbox"
            :checked="page.notes === 'end'"
            @change="page.notes = ($event.target as HTMLInputElement).checked ? 'end' : null"
          />
          Comments at the end</label
        >
        <details v-if="charts.length" open>
          <summary>Charts</summary>
          <div class="stack">
            <label v-for="chart in charts" :key="chart.key" class="stack"
              >{{ scope === 'file' ? chart.key.slice(0, chart.key.lastIndexOf('/')) + ' · ' : '' }}{{ chart.name }}
              <select class="select" v-model="places[chart.key]">
                <option value="cells">Where it stands on the sheet</option>
                <option value="page">On its own page</option>
                <option value="none">Not printed</option>
              </select>
            </label>
          </div>
        </details>
        <details>
          <summary>Header and footer</summary>
          <div class="stack">
            <label class="row"><input type="checkbox" v-model="page.own[0]" /> Different first page</label>
            <label class="row"><input type="checkbox" v-model="page.own[1]" /> Different even pages</label>
            <template v-for="[part, title] in texts" :key="part">
              <fieldset v-if="page[part]" class="stack">
                <legend>{{ title }}</legend>
                <input
                  v-for="(side, i) in ['left', 'middle', 'right']"
                  :key="side"
                  class="input"
                  maxlength="120"
                  :aria-label="title + ', ' + side"
                  :placeholder="side[0]!.toUpperCase() + side.slice(1)"
                  v-model="page[part]![i]"
                />
              </fieldset>
              <p v-else class="hint">
                The {{ title.toLowerCase() }} of this workbook has fonts or pictures. It stays in the file and is not printed
                here.
              </p>
            </template>
            <p class="hint">Write {page}, {pages}, {sheet}, {file}, {date} or {time} to fill these in.</p>
          </div>
        </details>
        <details>
          <summary>Order and page numbers</summary>
          <div class="stack">
            <label class="stack"
              >Order
              <select class="select" v-model="page.across">
                <option :value="false">Down, then to the right</option>
                <option :value="true">To the right, then down</option>
              </select>
            </label>
            <label class="stack"
              >Number of the first page
              <input class="input" type="number" min="0" max="32767" placeholder="Automatic" v-model.number="firstNumber" />
            </label>
            <label class="stack"
              >Rows per page (0 for automatic)
              <input class="input" type="number" min="0" max="10000" v-model.number="most" />
            </label>
          </div>
        </details>
      </div>
      <div class="paper">
        <PageBreaks
          v-if="breaking && used && own && !wrong && scope !== 'file'"
          v-model:page="page"
          class="view"
          :data="onSheet"
          :heights="own.heights"
        />
        <div
          v-else
          ref="view"
          class="view"
          role="img"
          :aria-label="pages.length ? `Page ${shown + 1} of ${pages.length}` : 'No page'"
        />
        <p v-if="cutCharts.length" role="status">
          {{ cutCharts.join(', ') }} {{ cutCharts.length === 1 ? 'goes' : 'go' }} over more than one page. Under Charts, choose
          its own page to keep a chart whole.
        </p>
        <p v-if="missing" class="hint" :id="omissions">{{ missing }}</p>
        <p v-if="wrong || error" role="alert">{{ wrong || error }}</p>
        <p v-else-if="working" role="status">Preparing the pages…</p>
        <p v-else-if="parts.some((p) => p.plan.cut)" role="status">
          A row or column is larger than the page. Its end will be missing.
        </p>
        <div class="row turn">
          <button
            type="button"
            class="btn"
            :aria-pressed="breaking"
            :disabled="scope === 'file' || !used"
            @click="breaking = !breaking"
          >
            <AppIcon name="table" :size="16" />Page breaks
          </button>
          <span class="grow" />
          <button
            type="button"
            class="icon-btn"
            aria-label="Previous page"
            title="Previous page"
            :disabled="breaking || !shown"
            @click="shown--"
          >
            <AppIcon name="left" />
          </button>
          <span aria-live="polite">{{ pages.length ? `Page ${shown + 1} of ${pages.length}` : 'No page' }}</span>
          <button
            type="button"
            class="icon-btn"
            aria-label="Next page"
            title="Next page"
            :disabled="breaking || shown >= pages.length - 1"
            @click="shown++"
          >
            <AppIcon name="chevron" />
          </button>
        </div>
      </div>
      <div class="row buttons">
        <button v-if="keeps" class="btn" type="button" :disabled="busy || !!wrong || !own" @click="save">
          <AppIcon :name="kept ? 'check' : 'save'" :size="16" />{{ kept ? 'Kept with the workbook' : 'Keep with the workbook' }}
        </button>
        <span class="grow" />
        <button class="btn" type="button" @click="emit('close')">Cancel</button>
        <button
          class="btn primary"
          type="submit"
          autofocus
          :aria-describedby="missing ? omissions : undefined"
          :disabled="!pages.length && !working"
        >
          <AppIcon name="print" :size="16" />Print
        </button>
      </div>
    </form>
  </ModalDialog>
</template>
<style scoped>
.print {
  display: grid;
  grid-template: minmax(0, 1fr) auto / minmax(220px, 300px) minmax(0, 1fr);
  gap: 16px 24px;
  flex: 1;
  min-height: 0;
}
.settings {
  align-content: start;
  padding-right: 8px;
}
.pair {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}
.paper {
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-height: 0;
}
.view {
  position: relative;
  flex: 1;
  min-height: 220px;
  overflow: hidden;
  background: var(--stage);
  border-radius: var(--r-s);
}
.turn {
  justify-content: center;
}
.buttons {
  grid-column: 1 / -1;
}
fieldset {
  min-width: 0;
  border: 0;
  padding: 0;
}
details .stack {
  margin-top: 8px;
}
summary {
  cursor: pointer;
}
@media (max-width: 700px) {
  .print {
    grid-template: auto minmax(260px, 1fr) auto / minmax(0, 1fr);
    overflow-y: auto;
  }
}
</style>
<style>
.sheet-page {
  position: relative;
  overflow: hidden;
  break-after: page;
  break-inside: avoid;
  color: #000;
  background: #fff;
  font:
    13px/18px system-ui,
    sans-serif;
  color-scheme: light;
  print-color-adjust: exact;
}
.sheet-page:last-child {
  break-after: auto;
}
/* Marks the edge where a row or column runs past the paper. Only the preview draws it. */
.sheet-page .cut-edge {
  position: absolute;
  left: 0;
  right: 0;
  bottom: 0;
  height: 6px;
  background: var(--tint);
  border-top: 2px solid var(--tint-ink);
  pointer-events: none;
}
.sheet-page.measuring {
  position: fixed;
  left: -100000px;
  top: 0;
  visibility: hidden;
}
.sheet-page .body {
  position: absolute;
  display: flex;
  overflow: hidden;
}
.sheet-page .body > div {
  position: relative;
  flex: none;
}
.sheet-page .over {
  position: absolute;
  inset: 0 auto auto 0;
}
.sheet-page .floats,
.sheet-page .floats > div {
  position: absolute;
  overflow: hidden;
}
.sheet-page .floats > div {
  box-sizing: border-box;
  background: #fff;
  outline: 1px solid #bbb;
  outline-offset: -1px;
}
.sheet-page table {
  table-layout: fixed;
  border-collapse: collapse;
}
.sheet-page td {
  padding: 1px 4px;
  min-height: 18px;
  height: 20px;
  vertical-align: bottom;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
.sheet-page .lines td {
  border: 1px solid #bbb;
}
.sheet-page .names td,
.sheet-page .name {
  color: #555;
  text-align: center;
  background: #f1f1f1;
  overflow: hidden;
}
.sheet-page header,
.sheet-page footer {
  position: absolute;
  display: grid;
  grid-template-columns: 1fr 1fr 1fr;
  gap: 8px;
  font-size: 12px;
}
.sheet-page header {
  top: 7.6mm;
}
.sheet-page footer {
  bottom: 7.6mm;
}
.sheet-page :is(header, footer) span:nth-child(2) {
  text-align: center;
}
.sheet-page :is(header, footer) span:nth-child(3) {
  text-align: right;
}
</style>
