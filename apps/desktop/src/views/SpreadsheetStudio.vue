<script setup lang="ts">
import { backToNote, selectedLocation, usePlace } from '@/notes/jump';
import { isSpreadsheet, spreadsheets } from '@/spreadsheet/open';
import LargeWorkbook from '@/spreadsheet/LargeWorkbook.vue';
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { DataTable } from '@/bindings/DataTable';
import type { WorkbookSummary } from '@/bindings/WorkbookSummary';
import { call } from '@/lib/bridge';
import { defaultImportOptions, invokeDataCommand } from '@/lib/data';
import { useVisible } from '@/lib/shortcuts';
import { notify, recoveredReviews, saveSettings, settings, tabs } from '@/lib/store';
import ModalDialog from '@/components/ModalDialog.vue';
import { covers } from '@/spreadsheet/presentation';
import StudioScene from '@/components/work/StudioScene.vue';
import { history } from '@/lib/store';
import NoticeLine from '@/components/work/NoticeLine.vue';
import DataStudio from './DataStudio.vue';
import WorkbookScreen from '@/spreadsheet/WorkbookScreen.vue';
import { summary, content, readFailure } from '@/spreadsheet/read';
import { sheetView, plainSheet, type SheetView, type Position } from '@/spreadsheet/view';

const props = defineProps<{
  id: string;
  files: OpenedFile[];
  initialLeft: DataTable | null;
  asSheet?: boolean;
  compare?: boolean;
}>();
const source = shallowRef(props.files[0] ?? null);
const view = shallowRef<SheetView>();
const windowed = ref(false);
const workerTable = shallowRef<DataTable>();
const workerPartner = shallowRef<{ file: OpenedFile; table: DataTable }>();
const workerCompare = ref(false);
const large = computed(
  () =>
    !!source.value?.handle &&
    !source.value.error &&
    isSpreadsheet(source.value.name) &&
    (windowed.value || /\.(ods|xlsm)$/i.test(source.value.name)),
);
const available = shallowRef<WorkbookSummary>();
const attempted = ref<string>();
const alternative = ref('');
const positions = new Map<string, Position>();
const comparing = ref(
  !!props.compare || (!!props.initialLeft && !props.asSheet) || props.files.length > 1 || recoveredReviews.has(props.id),
);
const loading = ref(''),
  error = ref(''),
  pasting = ref(false),
  text = ref('');
// A file handoff can open several tabs. Wait until this one is visible.
watch(
  useVisible(),
  (visible) => {
    if (!visible || settings.spreadsheetNameSeen) return;
    notify('Data Studio is now Spreadsheet Studio. Your comparisons are under Compare.');
    void saveSettings({ spreadsheetNameSeen: true });
  },
  { immediate: true },
);

let generation = 0;
onBeforeUnmount(() => generation++);
function title(name: string) {
  const tab = tabs.find((t) => t.id === props.id);
  if (tab?.kind === 'tool') {
    tab.title = name;
    tab.files = source.value ? [source.value] : [];
  }
}
async function load(file: OpenedFile, requested?: string, options = defaultImportOptions(), panel?: 'read') {
  if (view.value?.protectedEdits?.()) {
    notify('Save a copy or finish editing before opening a different sheet.');
    return;
  }
  if (!file.handle || file.error) {
    source.value = null;
    error.value = file.error ? readFailure(file.error) : 'Could not open this spreadsheet. Choose a readable file.';
    return;
  }
  if (!isSpreadsheet(file.name)) {
    comparing.value = true;
    return;
  }
  const current = ++generation;
  error.value = '';
  if (!requested || source.value !== file) available.value = undefined;
  attempted.value = requested;
  if (file !== source.value || options.headerRow !== null) windowed.value = false;
  source.value = file;
  title(file.name);
  if (large.value) {
    view.value = undefined;
    loading.value = '';
    return;
  }
  loading.value = 'Reading ' + (requested ?? file.name) + '…';
  try {
    const previous = view.value;
    // The current grid stays usable while the worker reads another sheet or import setting.
    const canSwitch = () => {
      if (current !== generation || previous !== view.value) return false;
      if (!previous?.protectedEdits?.()) return true;
      notify('Kept your spreadsheet edits.', 'Save a copy or finish editing before reading again.');
      return false;
    };
    const book =
      available.value && requested && options.headerRow === null && !options.delimiter
        ? available.value
        : requested && previous
          ? await summary(file, options)
          : ((await call('runTool', {
              kind: 'sheet.summary',
              handles: [file.handle],
              params: { options, windowed: options.headerRow === null },
            })) as WorkbookSummary & { windowed?: boolean });
    if (!canSwitch()) return;
    if ('windowed' in book && book.windowed) {
      windowed.value = true;
      view.value = undefined;
      return;
    }
    const info = requested
      ? book.sheets.find((s) => s.name === requested)
      : (book.sheets.find((s) => !s.hidden) ?? book.sheets[0]);
    if (!info) {
      error.value = 'This workbook has no sheets to show. Open another spreadsheet.';
      return;
    }
    available.value = book;
    attempted.value = info.name;
    const { sheet, table } = await content(file, info.name, options);
    if (!canSwitch()) return;
    if (previous)
      positions.set(previous.sheet.name, {
        heading: previous.heading,
        confirmed: previous.confirmed,
        selection: previous.selection,
        zoom: previous.zoom,
      });
    const saved = positions.get(sheet.name);
    const screen = sheetView(props.id, file, book, info, sheet, saved, table);
    screen.customReading = !!(options.delimiter || options.encoding);
    if (options.headerRow !== null) {
      if (!table) screen.heading = options.headerRow + 1;
      screen.confirmed = true;
    } else if (!saved && [...book.notices, ...sheet.notices].some((n) => /encoding|quoted field|separator/i.test(n)))
      screen.panel = 'read';
    if (panel) screen.panel = panel;
    view.value = screen;
  } catch (e) {
    if (current === generation) {
      error.value = readFailure(e);
      const others = available.value?.sheets.filter((s) => s.name !== attempted.value);
      alternative.value = others?.find((s) => !s.hidden)?.name ?? others?.[0]?.name ?? '';
    }
  } finally {
    if (current === generation) loading.value = '';
  }
}
async function blank() {
  if (loading.value) return;
  try {
    const file = (await call('runTool', { kind: 'sheet.new', handles: [], params: {} })) as OpenedFile;
    await load(file);
  } catch (e) {
    error.value = readFailure(e);
  }
}
const previous = computed(() =>
  settings.keepRecents ? history.value.filter((h) => h.file && isSpreadsheet(h.name)).slice(0, 3) : [],
);
async function pick() {
  if (loading.value) return;
  const current = ++generation;
  try {
    const [file] = await call('pickFiles', { many: false, kinds: ['document'], only: spreadsheets });
    if (!file || current !== generation) return;
    if (!isSpreadsheet(file.name)) {
      error.value = 'Choose a CSV, TSV, XLSX, XLSM or ODS file. For other tables, choose Compare two files.';
      return;
    }
    await load(file);
  } catch (e) {
    if (current === generation) error.value = readFailure(e);
  }
}
function showTable(table: DataTable, name: string) {
  const info = { name, hidden: false, rows: table.rows.length + 1, columns: table.headers.length };
  const book: WorkbookSummary = { name, kind: 'clipboard', sheets: [info], notices: [] };
  source.value = null;
  view.value = sheetView(props.id, null, book, info, plainSheet(table, name), undefined, table);
  title(name);
}
if (props.asSheet && props.initialLeft) showTable(props.initialLeft, props.initialLeft.sourceName);
async function paste() {
  if (loading.value || !text.value.trim()) return;
  const current = ++generation;
  loading.value = 'Reading pasted cells…';
  error.value = '';
  try {
    const table = await invokeDataCommand<DataTable>('dataPaste', { text: text.value });
    if (current !== generation) return;
    showTable(table, 'Pasted cells');
    pasting.value = false;
    text.value = '';
  } catch (e) {
    if (current === generation) error.value = readFailure(e);
  } finally {
    if (current === generation) loading.value = '';
  }
}
const comparisonFiles = computed(() => {
  const left = props.files.length ? props.files : source.value ? [source.value] : [];
  if (workerPartner.value) return [...left, workerPartner.value.file];
  return view.value?.partner ? [...left, view.value.partner.file] : left;
});
function back() {
  if (large.value) {
    comparing.value = false;
    workerTable.value = undefined;
    workerPartner.value = undefined;
    workerCompare.value = false;
    return;
  }
  if (!view.value) return;
  comparing.value = false;
  view.value.compare = null;
  view.value.partner = null;
  view.value.panel = null;
  void nextTick(() => view.value?.grid?.focus());
}
const linked = usePlace(
  () => source.value?.handle,
  async (place) => {
    const file = source.value;
    if (!file || !place.cells || large.value) return;
    if (!view.value || (place.sheet && view.value.sheet.name !== place.sheet)) await load(file, place.sheet);
    const v = view.value;
    if (!v || (place.sheet && place.sheet !== v.sheet.name)) return;
    if (v.table || v.compare || comparing.value) {
      notify('The original sheet is needed', 'Go back to the original sheet and reopen the link.');
      return;
    }
    await nextTick();
    const loc = selectedLocation(place.cells, v.rows, v.columns);
    if (!loc) return notify('These cells are hidden', 'Check the filter or the sheet before opening the link again.');
    const [r, c, rr, cc] = loc;
    v.grid?.select(r, c);
    if (r !== rr || c !== cc) v.grid?.select(rr, cc, true);
    v.grid?.focus();
  },
);
if (source.value && !comparing.value && !linked.value) void load(source.value);
</script>
<template>
  <DataStudio
    v-if="comparing || view?.compare"
    :id="id"
    :files="comparisonFiles"
    :compare="compare"
    :initial-right="workerPartner?.table ?? view?.partner?.table"
    :initial-left="workerTable ?? view?.compare ?? view?.table ?? initialLeft"
    :embedded="!!view || workerCompare"
    @back="back"
  />
  <section
    v-show="!(comparing || view?.compare)"
    class="spreadsheet"
    data-studio="sheet"
    aria-label="Spreadsheet Studio"
    :aria-busy="!!loading"
  >
    <LargeWorkbook
      v-if="large && source && (!comparing || workerCompare)"
      :id="id"
      :file="source"
      :key="source.handle"
      :embedded="workerCompare"
      @compare="
        (data, right) => {
          workerTable = data;
          workerPartner = right;
          workerCompare = true;
          comparing = true;
        }
      "
      @replaced="
        (file) => {
          source = file;
          title(file.name);
        }
      "
      @read="(name, options) => source && load(source, name, options, 'read')"
    />
    <div v-else-if="!view && !loading && error && alternative && available" class="start scroll">
      <form class="stack" @submit.prevent="source && load(source, alternative)">
        <h1 class="clip">{{ available.name }}</h1>
        <p>Could not open {{ attempted }}.</p>
        <label class="stack"
          >Choose another sheet
          <select aria-label="Choose another sheet" class="select" v-model="alternative">
            <option v-for="s of available.sheets" :key="s.name" :value="s.name" :disabled="s.name === attempted">
              {{ s.name }}{{ s.hidden ? ' · Hidden' : '' }}
            </option>
          </select>
        </label>
        <button type="submit" class="btn primary">Open sheet</button>
      </form>
    </div>
    <StudioScene
      v-else-if="!view && (!loading || pasting)"
      kind="sheet"
      :actions="[
        { label: 'Open spreadsheet', run: pick },
        { label: 'New spreadsheet', run: blank },
        {
          label: 'Paste cells',
          run: () => {
            pasting = true;
            error = '';
          },
        },
      ]"
    >
      <button class="more" @click="comparing = true">Compare two files</button>
      <div v-if="previous.length" class="recents">
        <button type="button" class="more clip" v-for="h in previous" :key="h.id" @click="load(h.file!)">
          <span v-if="covers.has(h.file!.revision)" class="sample" aria-hidden="true"
            ><span v-for="(row, i) in covers.get(h.file!.revision)" :key="i"
              ><span class="clip" v-for="(v, j) in row" :key="j">{{ v }}</span></span
            ></span
          >{{ h.name }}
        </button>
      </div>
    </StudioScene>
    <p role="status" v-if="loading && !pasting" class="loading">{{ loading }}</p>
    <NoticeLine
      v-if="error && !pasting"
      tone="failed"
      :message="error"
      :action="
        source ? { label: 'Try again', run: () => source && load(source, attempted) } : { label: 'Choose another', run: pick }
      "
    />
    <button v-if="linked && source && !large" class="btn quiet return-note" @click="backToNote(source.handle)">
      Back to note
    </button>
    <WorkbookScreen
      v-if="view"
      :view="view"
      @sheet="(name) => source && load(source, name)"
      @read="(options) => source && load(source, view?.sheet.name, options)"
      @compare="comparing = true"
      @replaced="
        (file) => {
          const sheet = view?.sheet.name;
          view = undefined;
          void load(file, sheet);
        }
      "
    />
    <ModalDialog v-if="pasting" title="Paste cells" @close="!loading && (pasting = false)">
      <label class="stack"
        >Pasted cells<textarea
          class="input"
          v-model="text"
          rows="8"
          autofocus
          :disabled="!!loading"
          spellcheck="false"
        ></textarea>
      </label>
      <p role="alert" v-if="error">{{ error }}</p>
      <div class="row">
        <button
          type="button"
          class="btn"
          :disabled="!!loading"
          @click="
            pasting = false;
            error = '';
          "
        >
          Cancel
        </button>
        <button type="button" class="btn primary" :disabled="!text.trim() || !!loading" @click="paste">
          {{ loading || 'Show cells' }}
        </button>
      </div>
    </ModalDialog>
  </section>
</template>
<style scoped>
.more {
  display: block;
  color: white;
  text-decoration: underline;
  text-underline-offset: 4px;
  padding-block: 8px;
  background: transparent;
  border: none;
  cursor: pointer;
  max-width: 100%;
}
.sample {
  display: grid;
  font-size: 12px;
  width: 144px;
  background: var(--panel);
  color: var(--ink);
  border-radius: 6px;
  overflow: hidden;
  padding: 4px;
}
.sample > span {
  display: flex;
}
.sample > span > span {
  flex: 1;
  min-width: 0;
  border: 1px solid var(--line);
  padding: 1px 4px;
}
.sample > span:first-child {
  background: var(--tint);
}
.recents {
  display: flex;
  gap: 12px;
  flex-wrap: wrap;
}
.spreadsheet {
  height: 100%;
  display: flex;
  flex-direction: column;
  min-width: 0;
}
.loading {
  padding: 12px 16px;
  color: var(--muted);
}
.start {
  display: grid;
  place-items: center;
  min-height: 0;
  flex: 1;
  padding: 24px 16px;
  text-align: center;
}
.start svg {
  color: var(--action);
  margin: 0 auto 16px;
}
.start :deep(section) {
  padding-bottom: 4px;
}
.start > form,
.start > div {
  max-width: 100%;
}
</style>
