<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { papers, plainPage, type Page } from './aside';
import { measure, paperOf, plan, printSheet, sheetPage, type PrintData } from './pages';
/** Shows the pages as they will be printed. The settings can be kept with an Excel workbook. */
const props = defineProps<{
  /** What the workbook says about its page. */
  page?: Page | null | undefined;
  address: string;
  /** Whether the page can be written into the workbook. */
  keeps: boolean;
  busy: boolean;
  /** Reads the selection, the whole sheet or the area of the file. */
  read: (scope: Scope) => Promise<PrintData>;
  keep: (page: Page) => Promise<boolean>;
}>();
type Scope = 'selection' | 'sheet' | 'area';
const emit = defineEmits<{ close: [] }>();
const page = ref<Page>(props.page ? (JSON.parse(JSON.stringify(props.page)) as Page) : plainPage());
const scope = ref<Scope>(props.page?.area ? 'area' : props.address.includes(':') ? 'selection' : 'sheet'),
  repeat = ref(!!props.page?.titleRows),
  most = ref(0),
  shown = ref(0),
  error = ref(''),
  kept = ref(false),
  working = ref(true);
const data = shallowRef<PrintData>(),
  heights = shallowRef<number[]>([]);
/** The first row of the data repeats only when it is not the only one. */
const used = computed<PrintData | undefined>(
  () => data.value && { ...data.value, titleRows: repeat.value ? data.value.titleRows : [], most: limit.value ?? 0 },
);
const limit = computed(() => (Number.isInteger(most.value) && most.value >= 0 && most.value <= 10000 ? most.value : undefined));
const wrong = computed(() => {
  const [w, h] = paperOf(page.value),
    [top, right, bottom, left] = page.value.margins;
  if (page.value.margins.some((m) => typeof m !== 'number' || !(m >= 0)) || left + right > w - 10 || top + bottom > h - 10)
    return 'Choose smaller margins.';
  if (!(page.value.scale >= 10 && page.value.scale <= 400)) return 'Choose a size from 10 to 400%.';
  return limit.value === undefined ? 'Choose a whole number of rows between 0 and 10,000.' : '';
});
const pages = computed(() => (used.value?.rows.length && !wrong.value ? plan(used.value, page.value, heights.value) : undefined));
const size = computed({
  get: () => (page.value.fit ? (page.value.fit[1] ? 'page' : 'width') : page.value.scale === 100 ? 'full' : 'own'),
  set: (to: string) => {
    page.value.fit = to === 'width' ? [1, 0] : to === 'page' ? [1, 1] : null;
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
/** Columns go on one page when the file asks for nothing else and the text stays large enough to read. */
function fit() {
  if (!first || props.page || !pages.value) return;
  first = false;
  if (new Set(pages.value.pages.map((p) => p.columns[0])).size < 2) return;
  page.value.fit = [1, 0];
  if (pages.value.scale < 0.5) page.value.fit = null;
}
async function load() {
  const id = ++ticket;
  working.value = true;
  error.value = '';
  try {
    const next = await props.read(scope.value);
    if (id !== ticket) return;
    heights.value = measure(next, page.value);
    data.value = next;
    shown.value = 0;
    fit();
  } catch (e) {
    if (id !== ticket) return;
    data.value = undefined;
    error.value = e instanceof Error ? e.message : 'The cells could not be read.';
  } finally {
    if (id === ticket) working.value = false;
  }
}
let loading = Promise.resolve();
watch(scope, () => (loading = load()), { immediate: true });
function draw() {
  const host = view.value,
    now = pages.value;
  if (!host) return;
  host.replaceChildren();
  if (!now || !used.value) return;
  shown.value = Math.min(shown.value, now.pages.length - 1);
  const paper = host.appendChild(sheetPage(used.value, page.value, now, shown.value));
  const width = paperOf(page.value)[0] * (96 / 25.4),
    height = paperOf(page.value)[1] * (96 / 25.4);
  const room = Math.min(((host.clientWidth || 424) - 24) / width, ((host.clientHeight || 504) - 24) / height, 1);
  Object.assign(paper.style, {
    transform: `translate(-50%, -50%) scale(${room})`,
    left: '50%',
    top: '50%',
    position: 'absolute',
  });
}
watch([pages, shown], draw, { flush: 'post' });
watch(page, () => (kept.value = false), { deep: true });
watch(repeat, () => (kept.value = false));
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
  if (!pages.value || !used.value || working.value) return;
  error.value = '';
  try {
    await printSheet(used.value, page.value, pages.value);
    emit('close');
  } catch (e) {
    error.value = e instanceof Error ? e.message : 'Printing did not start.';
  }
}
async function save() {
  const titles = data.value?.titleRows.map((i) => data.value!.rows[i]!.source) ?? [];
  const rows = repeat.value ? (page.value.titleRows ?? (titles.length ? [titles[0]!, titles.at(-1)!] : null)) : null;
  kept.value = await props.keep({ ...page.value, titleRows: rows as Page['titleRows'] });
}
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
          </select>
        </label>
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
            <option value="page">Everything on one page</option>
            <option value="own">Own size</option>
          </select>
        </label>
        <label v-if="size === 'own'" class="stack"
          >Size in percent<input class="input" type="number" min="10" max="400" v-model.number="page.scale" />
        </label>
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
          ><input type="checkbox" v-model="repeat" :disabled="props.page?.titlesOther" /> Repeat the heading row on every
          page</label
        >
        <p v-if="props.page?.titlesOther" class="hint">
          This workbook repeats rows in a way that can't be shown here. That stays in the file.
        </p>
        <label class="row"><input type="checkbox" v-model="page.grid" /> Lines between cells</label>
        <label class="row"><input type="checkbox" v-model="page.headings" /> Row and column names</label>
        <label class="row"><input type="checkbox" v-model="page.centre[0]" /> In the middle of the page</label>
        <details>
          <summary>Header, footer and rows per page</summary>
          <div class="stack">
            <template v-for="part in ['header', 'footer'] as const" :key="part">
              <fieldset v-if="page[part]" class="stack">
                <legend>{{ part === 'header' ? 'Header' : 'Footer' }}</legend>
                <input
                  v-for="(side, i) in ['left', 'middle', 'right']"
                  :key="side"
                  class="input"
                  maxlength="120"
                  :aria-label="(part === 'header' ? 'Header, ' : 'Footer, ') + side"
                  :placeholder="side[0]!.toUpperCase() + side.slice(1)"
                  v-model="page[part]![i]"
                />
              </fieldset>
              <p v-else class="hint">
                The {{ part }} of this workbook has fonts or pictures. It stays in the file and is not printed here.
              </p>
            </template>
            <p class="hint">Write {page}, {pages}, {sheet}, {file}, {date} or {time} to fill these in.</p>
            <label class="stack"
              >Rows per page (0 for automatic)
              <input class="input" type="number" min="0" max="10000" v-model.number="most" />
            </label>
          </div>
        </details>
      </div>
      <div class="paper">
        <div ref="view" class="view" role="img" :aria-label="pages ? `Page ${shown + 1} of ${pages.pages.length}` : 'No page'" />
        <p v-if="wrong || error" role="alert">{{ wrong || error }}</p>
        <p v-else-if="working" role="status">Preparing the pages…</p>
        <p v-else-if="pages?.cut" role="status">A row or column is larger than the page. Its end will be missing.</p>
        <div class="row turn">
          <button
            type="button"
            class="icon-btn"
            aria-label="Previous page"
            title="Previous page"
            :disabled="!shown"
            @click="shown--"
          >
            <AppIcon name="left" />
          </button>
          <span aria-live="polite">{{ pages ? `Page ${shown + 1} of ${pages.pages.length}` : 'No page' }}</span>
          <button
            type="button"
            class="icon-btn"
            aria-label="Next page"
            title="Next page"
            :disabled="!pages || shown >= pages.pages.length - 1"
            @click="shown++"
          >
            <AppIcon name="chevron" />
          </button>
        </div>
      </div>
      <div class="row buttons">
        <button v-if="keeps" class="btn" type="button" :disabled="busy || !!wrong || !data" @click="save">
          <AppIcon :name="kept ? 'check' : 'save'" :size="16" />{{ kept ? 'Kept with the workbook' : 'Keep with the workbook' }}
        </button>
        <span class="grow" />
        <button class="btn" type="button" @click="emit('close')">Cancel</button>
        <button class="btn primary" type="submit" autofocus :disabled="!pages && !working">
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
  flex: none;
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
