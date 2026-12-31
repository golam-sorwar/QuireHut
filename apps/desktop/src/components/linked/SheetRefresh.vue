<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { ApiProject } from '@/bindings/ApiProject';
import type { LinkedSnapshot } from '@/bindings/LinkedSnapshot';
import type { OpenedFile } from '@/bindings/OpenedFile';
import AppIcon from '@/components/AppIcon.vue';
import SidePanel from '@/components/work/SidePanel.vue';
import { asError, call } from '@/lib/bridge';
import { defaultImportOptions, type DataTable } from '@/lib/data';
import { explain, plural } from '@/lib/format';
import { sent } from '@/lib/sendTo/handOff';
import { extent } from '@/lib/sendTo/linkedTable';
import { apiLink, arrivals, rememberOrigin, waiting, type Arrival } from '@/lib/sendTo/route';
import {
  arrange,
  blockFor,
  cellsOf,
  editsFor,
  markOf,
  mostCells,
  plainValue,
  readLinks,
  sameRows,
  shownDifference,
  valuesOf,
  type SheetLink,
  type SheetValue,
} from '@/lib/sendTo/sheetRefresh';
import { isSame, keepValues } from '@/lib/sendTo/snapshots';
import { activeId, notify, openTool, settings } from '@/lib/store';
import { block, type Edit } from '@/spreadsheet/edit';
import type { Kept } from '@/spreadsheet/kept';
import ChangeTable from './ChangeTable.vue';
import EarlierValues from './EarlierValues.vue';
/** New rows for cells of this sheet, from an API answer or a file. The sheet never sends a request. It shows what would
 * change, keeps the values from before, and writes only when a person applies it. */
const props = defineProps<{
  tab: string;
  file: OpenedFile;
  sheet: string;
  /** The selected cells as the file counts them. */
  address: string;
  rows: number;
  /** The columns in view, as the file counts them. */
  columns: number[];
  /** Whether rows are filtered or sorted. */
  filtered: boolean;
  /** Whether rows can be added at the end. */
  excel: boolean;
  revision: number;
  busy: boolean;
  kept: Kept;
  /** Where a row of the file is in view. */
  position: (source: number) => Promise<number | null | undefined>;
  read: (row: number, column: number, rows: number, columns: number) => Promise<SheetValue[][]>;
  change: (edits: Edit[]) => Promise<boolean>;
  paste: (row: number, column: number, text: string) => Promise<boolean>;
}>();
const emit = defineEmits<{ close: [] }>();
const links = computed(() => readLinks(props.kept.data.value.linked));
const link = computed(() => links.value[props.sheet]);
// The key exists before the first refresh, so that the earlier values belong to these cells from the start.
const fresh = crypto.randomUUID();
const chosen = ref('');
const single = computed(() => !props.address.includes(':'));
const cells = computed(
  () =>
    chosen.value ||
    link.value?.cells ||
    (single.value ? cellsOf({ row: 1, column: 1 }, Math.max(1, props.rows), Math.max(1, props.columns.length)) : props.address),
);
/** Rows came or went since the last refresh, so a person says again which cells are meant. */
const moved = ref(false);
const working = ref(false),
  problem = ref(''),
  done = ref(''),
  unkept = ref(false),
  snapshots = ref(0);
interface Review {
  from: string;
  at: { row: number; column: number };
  before: string[][];
  after: string[][];
  unused: string[];
  money: string[];
  back: boolean;
}
const review = shallowRef<Review>();
const difference = computed(() => review.value && shownDifference(review.value.before, review.value.after));
let serial = 0;
function clear() {
  serial++;
  review.value = undefined;
  problem.value = done.value = '';
  unkept.value = false;
  working.value = false;
  moved.value = false;
}
function choose() {
  clear();
  chosen.value = props.address;
}
async function remember(patch: Partial<SheetLink>) {
  const next: SheetLink = { key: link.value?.key ?? fresh, cells: cells.value, ...link.value, ...patch };
  await props.kept.set('linked', { ...links.value, [props.sheet]: next });
}
async function perform(work: (current: () => boolean) => Promise<void>) {
  if (working.value) return;
  const mine = ++serial;
  working.value = true;
  problem.value = done.value = '';
  moved.value = false;
  try {
    await work(() => mine === serial);
  } catch (e) {
    if (mine !== serial) return;
    problem.value = e instanceof Error ? e.message : explain(asError(e)).title;
  } finally {
    if (mine === serial) working.value = false;
  }
}
/** The chosen cells as they are now. Hidden or sorted rows would send values into the wrong cells. */
async function current() {
  const area = extent(cells.value);
  if (!area) throw Error('Select the cells with their headings first.');
  const lastColumn = area.column + area.width - 1,
    lastRow = Math.min(props.rows, area.row + area.height - 1);
  if (area.width > 256 || (lastRow - area.row + 1) * area.width > mostCells)
    throw Error(`Select up to ${mostCells.toLocaleString()} cells and 256 columns.`);
  if (props.filtered) throw Error('Show all rows in their original order first.');
  const shown = props.columns.slice(area.column - 1, lastColumn).every((column, i) => column === area.column + i);
  if (!shown || (lastRow >= area.row && (await props.position(lastRow)) !== lastRow))
    throw Error('Show the hidden rows and columns of these cells first.');
  const last = area.row + area.height - 1;
  if (!chosen.value && link.value?.place) {
    const now = { rows: props.rows, below: await markBelow(last, area.column, area.width) };
    if (!sameRows(link.value.place, now, last)) {
      moved.value = true;
      throw Error(
        'The rows of this sheet are not where they were after the last refresh. Select the cells with their headings, then choose Use the selected cells. Nothing was changed.',
      );
    }
  }
  const found = lastRow < area.row ? [] : await props.read(area.row, area.column, lastRow - area.row + 1, area.width);
  return { at: { row: area.row, column: area.column }, width: area.width, before: valuesOf(found, props.excel) };
}
/** What stands in the row below the cells tells later whether rows came or went. */
async function markBelow(last: number, column: number, width: number) {
  return last < props.rows ? markOf((await props.read(last + 1, column, 1, width))[0]) : 0;
}
/** Looks at what is below, so that more rows never cover other cells. */
async function roomFor(after: string[][], { at, before }: Awaited<ReturnType<typeof current>>) {
  const width = after[0]?.length ?? 0;
  if (Math.max(after.length, before.length) * width > mostCells)
    throw Error(`These are too many rows for one refresh. It takes up to ${mostCells.toLocaleString()} cells.`);
  const from = at.row + before.length,
    to = Math.min(props.rows, at.row + after.length - 1);
  if (to >= from) {
    if ((await props.position(to)) !== to) throw Error('Show the hidden rows and columns of these cells first.');
    const below = await props.read(from, at.column, to - from + 1, width);
    if (below.some((row) => row.some(([, raw, formula]) => raw || formula != null)))
      throw Error('There are other cells below. Move them, or select all cells that are to be replaced.');
  }
  if (at.row + after.length - 1 > props.rows && !props.excel)
    throw Error('This kind of file can’t take more rows here. Save the sheet as an Excel copy and refresh that.');
}
const compare = (arrival: Arrival) =>
  perform(async (still) => {
    review.value = undefined;
    const now = await current();
    const { after, unused, money } = arrange(now.before, arrival);
    await roomFor(after, now);
    if (still()) review.value = { from: arrival.from, at: now.at, before: now.before, after, unused, money, back: false };
  });
const goBack = (snapshot: LinkedSnapshot) =>
  perform(async (still) => {
    review.value = undefined;
    const now = await current();
    const names = (row: string[] = []) => row.map((name) => plainValue(name).trim()).join('\u0000');
    if (now.before.length && names(now.before[0]) !== names(snapshot.rows[0]))
      throw Error(
        'The headings of these cells are not the ones of the earlier values, so they could go into the wrong cells. Select the cells with the same headings first. Nothing was changed.',
      );
    const width = Math.max(now.before[0]?.length ?? 0, snapshot.rows[0]!.length);
    const wide = (rows: string[][]) => rows.map((row) => [...row, ...Array<string>(width - row.length).fill('')]);
    now.before = wide(now.before);
    const after = wide(snapshot.rows);
    if (width > now.width) throw Error('Select cells as wide as the earlier values first.');
    await roomFor(after, now);
    const from = new Date(snapshot.taken).toLocaleString();
    if (still()) review.value = { from, at: now.at, before: now.before, after, unused: [], money: [], back: true };
  });
const apply = () =>
  perform(async (still) => {
    const plan = review.value;
    if (!plan) return;
    const { at, before, after } = plan;
    const again = await current();
    const same = JSON.stringify(valuesOnly(again.before)) === JSON.stringify(valuesOnly(before));
    if (!still()) return;
    if (!same) {
      review.value = undefined;
      throw Error('The sheet changed during the review. Compare the rows again.');
    }
    const source = { name: props.file.name, sheet: props.sheet, cells: cells.value };
    if (before.length && !unkept.value) {
      try {
        if (await keepValues(link.value?.key ?? fresh, source, before)) snapshots.value++;
      } catch {
        if (still()) unkept.value = true;
        return;
      }
    }
    const { width } = again;
    const height = Math.min(props.rows, at.row + after.length - 1) - at.row + 1;
    const looks = height > 0 ? await props.read(at.row, at.column, height, Math.max(width, after[0]!.length)) : [];
    const shows = (row: number, column: number) => !props.excel || looks[row]?.[column]?.[3] !== undefined;
    const end = at.row + after.length - 1;
    // Rows that go away become empty.
    const below = after.length < before.length ? 0 : await markBelow(end, at.column, after[0]!.length);
    if (!still()) return;
    const edits = editsFor(before, after, at, shows);
    const place = { rows: Math.max(props.rows, end), below };
    const grows = at.row + after.length - 1 > props.rows || at.column + after[0]!.length - 1 > props.columns.length;
    const rest = Array.from({ length: Math.max(0, before.length - after.length) }, () => after[0]!.map(() => ''));
    // A sheet may be read again while it gets larger. What has to be remembered is written down before that.
    const rows = after.length;
    review.value = undefined;
    const larger = grows ? blockFor(after, at, shows) : undefined;
    const written = await (larger
      ? props.paste(at.row, at.column, block([...larger.lines, ...rest]))
      : !edits.length || props.change(edits));
    if (!written) throw Error('The cells were not changed. Look at the message above the sheet.');
    // Days with a time and very large numbers can't be part of a block.
    const twice = !!larger?.edits.length;
    if (twice && !(await props.change(larger.edits)))
      throw Error('The new rows are there, but some days or numbers are missing. Choose Undo and try again.');
    arrivals.delete(props.tab);
    sent.delete(props.tab);
    chosen.value = '';
    unkept.value = false;
    await remember({ cells: cellsOf(at, rows, after[0]!.length), place }).catch(() => {});
    done.value = `Changed ${plural(edits.length, 'cell')}. ${twice ? 'Undo twice' : 'Undo'} brings the values back.`;
    notify(plan.back ? 'The earlier values are back' : 'The sheet has the new rows', done.value);
  });
/** Empty cells at the end say nothing about whether a sheet changed. */
const valuesOnly = (rows: string[][]) => rows.map((row) => row.join('\u0000').replace(/\u0000+$/, ''));

// ---- where new rows come from ----
const requests = shallowRef<{ file: OpenedFile; names: string[] }>(),
  request = ref(1);
/** Nothing is sent from here. API Studio shows the request, and a person sends it there. */
function wait() {
  waiting.value = { tab: props.tab, name: props.file.name };
}
const openRequest = () =>
  perform(async () => {
    const place = link.value?.request;
    const found = place && (await call('openPlace', { id: place.id }));
    const here = activeId.value;
    openTool('developer-tools', [], { utility: 'api', routeSerial: Date.now() });
    if (activeId.value === here) return;
    if (found) apiLink.value = { file: found, request: place.request };
    wait();
    rememberOrigin({ id: here });
  });
const chooseProject = () =>
  perform(async (still) => {
    const [file] = await call('pickFiles', { many: false, kinds: ['file'], any: true });
    if (!file) return;
    try {
      const project = (await call('apiStudio', { ask: { act: 'open', handle: file.handle } })) as ApiProject;
      if (!project.requests?.length) throw Error();
      const names = project.requests.map((r, i) => `${i + 1} · ${r.method} ${r.name}`);
      if (still()) {
        requests.value = { file, names };
        request.value = 1;
      }
    } catch {
      throw Error('Couldn’t open this project. Choose a saved API Studio project.');
    } finally {
      await call('apiStudio', { ask: { act: 'closeProject', handle: file.handle } }).catch(() => {});
    }
  });
const useRequest = () =>
  perform(async () => {
    const from = requests.value;
    if (!from) return;
    const id = await call('linkFile', { handle: from.file.handle });
    const title = from.names[request.value - 1] ?? '';
    await remember({ request: { id, name: from.file.name, request: request.value, title: title.slice(0, 200) || 'Request' } });
    requests.value = undefined;
  });
async function chooseFile() {
  let arrival: Arrival | undefined;
  await perform(async (still) => {
    const [file] = await call('pickFiles', { many: false, kinds: ['file'], only: ['csv', 'tsv', 'xlsx', 'json'] });
    if (!file) return;
    try {
      const options = { ...defaultImportOptions(), ...(/\.json$/i.test(file.name) ? {} : { headerRow: 0 }) };
      const table = (await call('runTool', { kind: 'data.import', handles: [file.handle], params: { options } })) as DataTable;
      if (still()) arrival = { from: file.name, rows: [table.headers, ...table.rows.map((row) => row.cells)] };
    } catch {
      throw Error('Couldn’t read rows from this file. The sheet is unchanged.');
    } finally {
      void call('forget', { handles: [file.handle] }).catch(() => {});
    }
  });
  if (arrival) await compare(arrival);
}
function dismiss() {
  arrivals.delete(props.tab);
  sent.delete(props.tab);
  clear();
}
const isWaiting = computed(() => waiting.value?.tab === props.tab);
watch(
  () => arrivals.get(props.tab),
  (arrival) => {
    if (!arrival) return;
    clear();
    void compare(arrival);
  },
  { immediate: true },
);
// Another sheet, other cells or an edit make a review say something that is no longer true.
watch([() => props.sheet, cells], () => review.value && clear());
watch(
  () => props.revision,
  () => {
    if (review.value && !working.value) {
      clear();
      problem.value = 'The sheet changed. Compare the rows again.';
    }
  },
);
onBeforeUnmount(() => serial++);
const again = computed(() => arrivals.get(props.tab));
</script>
<template>
  <SidePanel title="Refresh data" size="sheet" @close="emit('close')">
    <div class="stack refresh">
      <p>
        Cells <strong>{{ cells }}</strong> · The first row holds the headings.
      </p>
      <button
        v-if="address && !single && (moved || address !== cells)"
        type="button"
        class="btn quiet"
        :disabled="busy || working"
        @click="choose"
      >
        Use the selected cells, {{ address }}
      </button>
      <template v-if="review && difference">
        <h3>{{ review.back ? 'Go back to earlier values' : 'Review the new rows' }}</h3>
        <p class="hint">From {{ review.from }}</p>
        <ChangeTable v-if="!isSame(difference)" :difference="difference" :at="review.at" :show="plainValue" />
        <p v-else role="status">The sheet has these values already.</p>
        <p v-if="review.unused.length" class="hint">
          Not in this sheet, so left out: {{ review.unused.join(', ').slice(0, 300) }}
        </p>
        <p v-if="review.money.length" class="hint">Written as numbers, without the currency: {{ review.money.join(', ') }}</p>
        <p v-if="!settings.keepRecents" class="hint">Recent files are off, so the values from before are not kept here.</p>
        <p v-if="unkept" role="alert">The values from before can’t be kept on this computer. Nothing has changed yet.</p>
        <div class="row wrap">
          <button type="button" class="btn" :disabled="working" @click="dismiss">Cancel</button>
          <button v-if="!isSame(difference)" type="button" class="btn primary" :disabled="busy || working" @click="apply">
            {{ unkept ? 'Apply without keeping them' : review.back ? 'Go back' : 'Apply' }}
          </button>
        </div>
      </template>
      <template v-else>
        <h3>Get new rows</h3>
        <template v-if="link?.request">
          <p class="source">
            {{ link.request.title }}<small>{{ link.request.name }}</small>
          </p>
          <button type="button" class="btn primary" :disabled="busy || working" @click="openRequest">Open this request</button>
        </template>
        <template v-if="requests">
          <label class="field"
            ><span class="label">Request in {{ requests.file.name }}</span
            ><select v-model="request" class="select" :disabled="working">
              <option v-for="(name, i) in requests.names" :key="i" :value="i + 1">{{ name }}</option>
            </select></label
          >
          <div class="row wrap">
            <button type="button" class="btn" :disabled="working" @click="requests = undefined">Cancel</button>
            <button type="button" class="btn primary" :disabled="working" @click="useRequest">Use this request</button>
          </div>
        </template>
        <button v-else type="button" class="btn" :disabled="busy || working" @click="chooseProject">
          <AppIcon name="code" :size="16" />{{ link?.request ? 'Choose another request' : 'Choose an API request' }}
        </button>
        <button v-if="!link?.request" type="button" class="btn" :disabled="busy || working" @click="openRequest">
          <AppIcon name="arrow" :size="16" />Open API Studio
        </button>
        <button type="button" class="btn" :disabled="busy || working" @click="chooseFile">
          <AppIcon name="table" :size="16" />Choose a file with new rows
        </button>
        <p v-if="isWaiting" role="status">
          Send the request in API Studio and collect the pages you need. Then choose Send to and Update “{{ file.name }}”.
        </p>
        <p v-else class="hint">
          This sheet sends nothing. A request opens in API Studio for you to send. Offline, a saved answer, a CSV file or the mock
          server works too.
        </p>
        <button v-if="again" type="button" class="btn" :disabled="busy || working" @click="compare(again)">
          Compare the rows from {{ again.from }} again
        </button>
      </template>
      <p v-if="working" role="status">Comparing…</p>
      <p v-if="problem" role="alert">{{ problem }}</p>
      <p v-if="done" role="status">{{ done }}</p>
      <EarlierValues v-if="link" :link="link.key" :kept="snapshots" :disabled="busy || working" @choose="goBack" />
    </div>
  </SidePanel>
</template>
<style scoped>
.refresh {
  gap: 12px;
  min-width: 0;
  overflow-wrap: anywhere;
}
h3 {
  font-size: 14px;
}
.source small {
  display: block;
  color: var(--muted);
}
[role='alert'] {
  color: var(--danger);
}
</style>
