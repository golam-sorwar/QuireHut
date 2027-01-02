<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { HandOff } from '@/bindings/HandOff';
import type { NoteFile } from '@/bindings/NoteFile';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import AddToNote from '@/notes/links/AddToNote.vue';
import { decodeLink, excerpt, label } from '@/notes/links/place';
import { notebook, type NoteList } from '@/notes/notebook';
import { call } from '@/lib/bridge';
import { activeId, openReviewedTable, openTool, tabs } from '@/lib/store';
import type { DataTable } from '@/lib/data';
import { DEV_TOOLS } from '@/lib/devtools/catalogue';
import { closeArrival, handOff, listLimit, remember, tableSize, textSize, tooLarge } from '@/lib/sendTo/handOff';
import { bounds, extent, readTable } from '@/lib/sendTo/linkedTable';
import {
  checkedTable,
  destinations,
  labels,
  literalNote,
  picturePayload,
  plainText,
  tableText,
  type Transfer,
  type Destination,
  type ExtraDestination,
} from '@/lib/sendTo';
import { openAsNewSheet } from '@/spreadsheet/starting';
import { incomingLines } from '@/words/clean';
import { apiInput, arrivals, arrive, reminderInput, rememberOrigin, toWord, waiting, type RunInput } from '@/lib/sendTo/route';
import { takeFromNote } from '@/lib/sendTo/undoNote';
const props = defineProps<Transfer & { noteShortcut?: boolean; more?: ExtraDestination[] }>();
const linkOnly = ref(false);
const shown = ref(false),
  busy = ref(false),
  error = ref('');
const trigger = useTemplateRef<HTMLButtonElement>('trigger');
const add = useTemplateRef<InstanceType<typeof AddToNote>>('add');
const buttons = useTemplateRef<HTMLElement>('buttons');
const linked = computed(() => !!(props.file && props.canLinkTable && bounds(props.cells)));
const found = shallowRef<DataTable>();
const choosing = ref<'letters' | 'api'>();
const rowChoices = { selected: 'Selected rows', visible: 'Visible rows', all: 'All saved rows' } as const;
const limit = computed(() => listLimit(choosing.value ?? 'api'));
function choose(target?: 'letters' | 'api') {
  choosing.value = target;
  error.value = '';
  void nextTick(() => buttons.value?.querySelector<HTMLButtonElement>('button:enabled')?.focus());
}
const hasTable = computed(() => !!(props.rows || props.table || linked.value));
const options = computed(() => {
  const source = props.file?.name ?? '';
  const sheet = !!props.cells && !!source;
  return destinations({
    place: !!props.file && !sheet,
    table: hasTable.value,
    linked: linked.value,
    markdown: !!props.markdown,
    text: !!props.text || !!props.literalText,
    picture: !!props.picture,
    letters: sheet && /\.(?:csv|xlsx|tsv)$/i.test(source),
    // Offered only when the tool that takes the rows is part of the application.
    api: sheet && /\.(?:csv|xlsx|tsv)$/i.test(source) && DEV_TOOLS.some((t: { id: string }) => t.id === 'api'),
    records: !!props.records || !!props.openSheet || !!found.value,
    cells: sheet,
    writing: !!props.writing,
    mock: !!props.mock,
  });
});
/** Said before anything is chosen, when the size of the selected cells already tells it. */
const misfit = computed(() => {
  const area = props.rows && props.cells ? extent(props.cells) : undefined;
  if (!area) return {};
  const size = { rows: area.height, columns: area.width, bytes: 0 };
  const why = (target: Destination) => tooLarge({ target, shape: 'table', size });
  return { note: why('note'), reminder: why('reminder'), document: why('document') } as Partial<
    Record<Destination, string | undefined>
  >;
});
/** The sheet that asked for new rows, as long as it is open somewhere else. */
const asking = computed(() => {
  const sheet = waiting.value;
  const offers = props.records || props.openSheet || props.rows || props.table;
  return offers && sheet && sheet.tab !== activeId.value && tabs.some((t) => t.id === sheet.tab) ? sheet : undefined;
});
const title = computed(
  () =>
    props.title ||
    (props.file ? label({ name: props.file.name, page: props.page, sheet: props.sheet, cells: props.cells }) : 'Selection'),
);
let owner = '';
let revision = 0;
function invalidate() {
  revision++;
  shown.value = false;
}
watch(activeId, invalidate, { flush: 'sync' });
onBeforeUnmount(invalidate);
let remind = false,
  task: string | undefined;
class Refused extends Error {}
/** Every transfer is described and measured here before anything is sent. */
function pack(target: Destination, shape: HandOff['shape'], size: HandOff['size'], scope?: HandOff['scope']) {
  const { file, page, sheet, cells } = props;
  const source = { name: file?.name ?? title.value, revision: file?.revision, page, sheet, cells };
  const record = handOff({ target, shape, source, size, scope });
  const problem = tooLarge(record);
  if (problem) throw new Refused(problem);
  return record;
}
const whole = (table: DataTable) => [table.headers, ...table.rows.map((row) => row.cells)];
/** What goes into a note, as it was when the person chose to send it. */
interface Packed {
  record: HandOff;
  rows?: string[][];
  png?: string;
  words: string;
}
let packed: (Packed & { links: Promise<string[] | undefined> }) | undefined;
/** The links that all notes have before anything is added, so that taking it back never removes an older one. */
const linksNow = () =>
  notebook<NoteList | null>({ act: 'list' }).then(
    (book) => book?.notes.flatMap((note) => note.links),
    () => undefined,
  );
function origin() {
  return { id: owner, focus: trigger.value ?? undefined };
}
function show() {
  owner = activeId.value;
  choosing.value = undefined;
  error.value = '';
  found.value = props.findTable?.();
  shown.value = true;
}
/** The way to a reminder without the list of choices. */
function remindMe() {
  owner = activeId.value;
  return run('reminder');
}
// The toolbar shortcut links to the source without copying the selected cells into the note.
function addLink() {
  if (!props.file || busy.value) return;
  owner = activeId.value;
  return run('note', true);
}
defineExpose({ start: show, remindMe, addLink });
function step(n: number) {
  const items = buttons.value?.querySelectorAll<HTMLButtonElement>('button:enabled');
  if (!items?.length) return;
  items[([...items].indexOf(document.activeElement as HTMLButtonElement) + items.length + n) % items.length]?.focus();
}
function added(note: NoteFile, key: string | undefined, created: boolean) {
  const from = origin(),
    mine = packed;
  void nextTick(() => {
    if (!mine) return;
    const undo = async () => takeFromNote(note, key, created, mine.words, await mine.links);
    remember(activeId.value, mine.record, undo);
  });
  if (linkOnly.value) return;
  // A new note is the task itself. An older one has a name, and perhaps a reminder, of its own.
  if (remind) reminderInput.value = { id: note.id, key, task: created ? undefined : task || title.value };
  void nextTick(() => rememberOrigin(from));
}
async function selected(target: Destination, refresh = false) {
  const rows =
    !refresh && (props.rows || props.table)
      ? await (props.rows ?? props.table)!()
      : linked.value && props.file
        ? await readTable(props.file, props.sheet, props.cells, false, props.reading)
        : undefined;
  if (!rows) {
    const area = extent(props.cells);
    const size = area && { rows: area.height, columns: area.width, bytes: 0 };
    throw new Refused((size && tooLarge({ target, shape: 'table', size })) || 'Choose fewer cells.');
  }
  const record = pack(target, 'table', tableSize(rows));
  const copy = checkedTable(rows);
  if (!copy) throw new RangeError();
  return { rows: copy, record };
}
async function chart(target: Destination) {
  const value = await props.picture!();
  const record = pack(target, 'picture', { rows: 0, columns: 0, bytes: Math.floor((value.length * 3) / 4) });
  const png = picturePayload(value);
  if (!png) throw new RangeError();
  return { png, record };
}
function noteText() {
  return props.literalText ? literalNote(props.literalText()) : props.text?.();
}
async function packNote(target: 'note' | 'reminder', asLink: boolean): Promise<Packed> {
  if (asLink) return { record: pack(target, 'link', { rows: 0, columns: 0, bytes: 0 }), words: '' };
  if (props.picture) return { ...(await chart(target)), words: '' };
  if (hasTable.value) {
    const { rows, record } = await selected(target);
    const words = rows.length === 1 && rows[0]!.length === 1 ? plainText(rows[0]![0]!) : tableText(rows);
    return { record, rows, words };
  }
  const words = noteText();
  if (words === undefined && props.literalText)
    throw new Refused('Select less text. The note can hold up to 2 MB including formatting.');
  return { record: pack(target, words ? 'text' : 'link', textSize(words ?? '')), words: words ?? '' };
}
async function body() {
  if (!packed) return '';
  if (packed.png) {
    const ref = await notebook<string>({ act: 'asset', data: packed.png });
    if (!/^assets\/[0-9a-f]{32}\.png$/i.test(ref)) throw Error();
    packed.words = '![Chart](' + ref + ')\n\n' + title.value;
  }
  return packed.words;
}
/** What a task is called: the chosen words, or those of the one chosen cell. */
async function taskName() {
  let words = props.taskWords?.() ?? props.quote;
  if (!words && props.rows) {
    const rows = await props.rows();
    if (rows?.length === 1 && rows[0]!.length === 1 && /\p{L}/u.test(rows[0]![0]!)) words = rows[0]![0];
  }
  const short = excerpt(words);
  return short && short.length > 80 ? short.slice(0, 80).replace(/\s+\S*$/, '') + '…' : short;
}
const listSize = (rows?: number[]) => ({
  rows: rows?.length ?? props.scope?.all ?? 0,
  columns: 0,
  bytes: props.file?.bytes ?? 0,
});
/** Hands the rows to the sheet that asked for them. They are compared there before anything changes. */
async function update() {
  const sheet = asking.value;
  if (!sheet || busy.value || owner !== activeId.value) return;
  const from = origin(),
    here = revision,
    source = title.value;
  const current = () => revision === here && owner === activeId.value && asking.value?.tab === sheet.tab;
  busy.value = true;
  error.value = '';
  try {
    let rows: string[][] | undefined, kinds: string[][] | undefined;
    if (props.records) {
      const table = await props.records();
      rows = whole(table);
      kinds = 'kinds' in table ? (table.kinds as string[][] | undefined) : undefined;
    } else rows = await (props.rows ?? props.table)?.();
    if (!current()) return;
    if (!rows) throw new Refused('These rows are too many to compare. Send fewer of them.');
    const record = pack('spreadsheet', 'table', tableSize(rows));
    arrive(sheet.tab, { from: source, rows, kinds });
    const mine = arrivals.get(sheet.tab);
    remember(sheet.tab, record, async () => {
      if (arrivals.get(sheet.tab) !== mine)
        return 'These rows were compared already. Use Undo in the sheet, or its earlier values.';
      arrivals.delete(sheet.tab);
      return undefined;
    });
    rememberOrigin(from);
    shown.value = false;
  } catch (e) {
    error.value = e instanceof Refused ? e.message : 'Couldn’t read these rows. Check the source and try again.';
  } finally {
    busy.value = false;
  }
}
function runMore(item: ExtraDestination) {
  if (busy.value || owner !== activeId.value) return;
  shown.value = false;
  item.run();
}
async function run(target: Destination, asLink = false, choice?: keyof typeof rowChoices) {
  if (busy.value || !options.value.includes(target) || owner !== activeId.value) return;
  error.value = '';
  const scope = props.scope;
  if (scope && (target === 'letters' || target === 'api') && !choice) return choose(target);
  const from = origin();
  const here = revision;
  const source = props.file?.handle,
    fileRevision = props.file?.revision,
    page = props.page,
    cells = props.cells,
    sheet = props.sheet;
  const current = () =>
    revision === here &&
    owner === activeId.value &&
    source === props.file?.handle &&
    fileRevision === props.file?.revision &&
    scope === props.scope &&
    page === props.page &&
    cells === props.cells &&
    sheet === props.sheet;
  busy.value = true;
  try {
    let sourceRows: number[] | undefined;
    if (choice) {
      if (!scope || scope.dirty || scope.blocked || !scope[choice] || scope.all > limit.value) return;
      if (choice !== 'all') {
        sourceRows = await scope.read(choice);
        if (!current() || sourceRows.length !== scope[choice] || new Set(sourceRows).size !== sourceRows.length) {
          error.value = 'The rows changed. Check the selection and try again.';
          return;
        }
      }
    }
    if (target === 'note' || target === 'reminder') {
      linkOnly.value = asLink;
      remind = target === 'reminder';
      const ready = await packNote(target, asLink);
      if (!current()) return;
      packed = { ...ready, links: linksNow() };
      const text = asLink || props.picture || hasTable.value ? undefined : ready.words;
      const name = (task = remind ? await taskName() : undefined);
      shown.value = false;
      await nextTick();
      if (current()) add.value?.start(name, { current, text });
      return;
    }
    let record: HandOff;
    let undo: (() => Promise<string | undefined>) | undefined;
    if (target === 'api' && props.file) {
      const { file, sheet, reading } = props;
      record = pack(target, 'file', listSize(sourceRows), choice);
      const before = new Set(tabs.map((t) => t.id));
      openTool('developer-tools', [], { utility: 'api', routeSerial: Date.now() });
      if (activeId.value === owner) throw Error();
      const input: RunInput = { file, sheet, reading, sourceRows };
      apiInput.value = input;
      // API Studio is one tab. When it was open before, only these rows leave it.
      if (before.has(activeId.value))
        undo = async () => {
          if (apiInput.value === input) apiInput.value = undefined;
          else if (!input.drop) return 'Choose another list in API Studio to replace these rows.';
          else if (!input.drop()) return 'API Studio is working with these rows. Stop the run first.';
          return undefined;
        };
    } else if (target === 'spreadsheet') {
      if (props.openSheet) {
        const file = await props.openSheet();
        if (!current()) {
          await call('forget', { handles: [file.handle] });
          return;
        }
        record = pack(target, 'file', { rows: 0, columns: 0, bytes: file.bytes });
        openTool('data-studio', [file]);
      } else {
        const table = found.value ?? (await props.records!());
        if (!current()) return;
        record = pack(target, 'table', tableSize(whole(table)));
        const kinds = 'kinds' in table ? (table.kinds as string[][] | undefined) : undefined;
        if (found.value || kinds) {
          if (!(await openAsNewSheet(table, current, kinds))) return;
        } else openReviewedTable(table, undefined, true);
      }
    } else if (target === 'mock') {
      record = pack(target, 'table', props.mockSize ?? { rows: 0, columns: 0, bytes: 0 });
      const back = props.mock?.();
      undo = async () => (back ? back() : 'Remove the route in Mock server.');
    } else {
      const name = title.value.slice(0, 240);
      if (target === 'letters') {
        record = pack(target, 'file', listSize(sourceRows), choice);
        toWord({
          name,
          lettersFrom: props.file,
          letterScope: {
            sheet: /\.xlsx$/i.test(props.file!.name) ? sheet : undefined,
            rows: sourceRows,
          },
        });
      } else if (target === 'linked' && props.file) {
        const { file, cells, sheet, reading } = props;
        const copy = await selected(target, true);
        if (!current()) return;
        const id = await call('linkFile', { handle: file.handle });
        const place = decodeLink(
          JSON.stringify({ version: 1, key: crypto.randomUUID(), id, name: file.name, cells, sheet, table: copy.rows, reading }),
        );
        if (!current()) return;
        if (!place) throw Error();
        record = copy.record;
        toWord({ name, rows: copy.rows, place });
      } else if (props.literalText) {
        const words = props.literalText();
        record = pack(target, 'text', textSize(words));
        const lines = incomingLines(words, 'selection');
        if (!current()) return;
        if (!lines.length) throw new Refused('Select a shorter passage for Document Studio.');
        toWord({ name, blocks: lines.map((text) => ({ text, locked: false })) });
      } else if (props.picture) {
        const copy = await chart(target);
        if (!current()) return;
        record = copy.record;
        toWord({ name, picture: copy.png, markdown: name });
      } else if (hasTable.value) {
        const copy = await selected(target);
        if (!current()) return;
        record = copy.record;
        toWord({ name, rows: copy.rows });
      } else {
        const markdown = props.markdown?.() ?? props.text?.() ?? '';
        record = pack(target, 'text', textSize(markdown));
        toWord({ name, markdown });
      }
    }
    const arrived = activeId.value;
    remember(arrived, record, undo ?? (() => closeArrival(arrived)));
    rememberOrigin(from);
    shown.value = false;
  } catch (e) {
    error.value =
      e instanceof Refused
        ? e.message
        : e instanceof RangeError
          ? 'Choose a table in which every row has the same number of cells, or a PNG picture.'
          : 'Couldn’t send this selection. Check the source and try again.';
    // A shortcut has no list of choices. It opens to say what went wrong.
    if (owner === activeId.value) shown.value = true;
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <button
    v-if="options.length || more?.length"
    type="button"
    title="Send to"
    aria-label="Send to"
    aria-haspopup="dialog"
    class="btn quiet send"
    ref="trigger"
    @click="show"
  >
    <AppIcon name="arrow" :size="16" /><span>Send to</span>
  </button>
  <Teleport to="body">
    <ModalDialog v-if="shown" title="Send to" @close="!busy && (shown = false)">
      <div ref="buttons" class="stack destinations" @keydown.down.prevent="step(1)" @keydown.up.prevent="step(-1)">
        <p class="clip muted">{{ title }}</p>
        <template v-if="choosing && scope">
          <strong>{{ labels[choosing] }}</strong>
          <p v-if="scope.dirty" role="alert">Save a copy and open it first. The saved file does not include these edits.</p>
          <p v-else-if="scope.blocked" role="alert">{{ scope.blocked }}</p>
          <p v-else-if="scope.all > limit" role="alert">
            Save a smaller list first. This tool reads up to {{ limit.toLocaleString() }} saved rows.
          </p>
          <template v-else>
            <p>Choose rows from the saved file. Each row includes all columns.</p>
            <p v-if="scope.hiddenColumns">Hidden columns included: {{ scope.hiddenColumns }}.</p>
            <button
              v-for="(label, key) in rowChoices"
              :key="key"
              type="button"
              class="btn quiet destination"
              :disabled="busy || !scope[key]"
              @click="run(choosing, false, key)"
            >
              <span
                >{{ label }} ({{ scope[key].toLocaleString() }})<small v-if="key === 'all' && scope.all > scope.visible"
                  >Includes {{ scope.all - scope.visible }} hidden or filtered out</small
                ></span
              >
            </button>
          </template>
          <button type="button" class="btn" :disabled="busy" @click="choose()">Back</button>
        </template>
        <template v-else>
          <button v-if="asking" type="button" class="btn quiet destination" :disabled="busy" @click="update">
            <AppIcon name="table" :size="18" /><span
              >Update “{{ asking.name }}”<small>Shows what differs first. Nothing changes before you apply it.</small></span
            >
          </button>
          <button
            type="button"
            v-for="dest in options"
            :key="dest"
            :disabled="busy || !!misfit[dest]"
            class="btn quiet destination"
            @click="run(dest)"
          >
            <AppIcon
              :name="
                dest === 'note'
                  ? 'note'
                  : dest === 'reminder'
                    ? 'history'
                    : dest === 'spreadsheet'
                      ? 'table'
                      : dest === 'api' || dest === 'mock'
                        ? 'code'
                        : 'page'
              "
              :size="18"
            />
            <span
              >{{ labels[dest]
              }}<small v-if="dest === 'api' || dest === 'letters'">{{
                scope ? 'Choose rows from the saved file' : 'Use all rows from the saved file'
              }}</small>
              <small v-if="misfit[dest]">{{ misfit[dest] }}</small>
              <small v-else-if="dest === 'document' && hasTable">Insert a copy of the selected cells</small>
              <small v-if="dest === 'spreadsheet' && found" class="clip">{{
                'The table ' + (found.headers.filter(Boolean).join(', ') || 'of this note')
              }}</small></span
            >
          </button>
          <button
            v-for="item in more"
            :key="item.id"
            type="button"
            :disabled="busy"
            class="btn quiet destination"
            @click="runMore(item)"
          >
            <AppIcon :name="item.icon" :size="18" />
            <span
              >{{ item.label }}<small v-if="item.hint">{{ item.hint }}</small></span
            >
          </button>
        </template>
        <p v-if="error" role="alert">{{ error }}</p>
        <p v-if="busy" role="status">Preparing selection…</p>
      </div>
    </ModalDialog>
  </Teleport>
  <AddToNote
    ref="add"
    :hidden="!noteShortcut"
    :start-link="addLink"
    :file="file"
    :page="page"
    :sheet="sheet"
    :cells="cells"
    :title="title"
    :session="session"
    :quote="quote"
    :sample="sample"
    :can-link-table="linked"
    :reading="reading"
    :body="!linkOnly && (hasTable || picture || text || literalText) ? body : undefined"
    @added="added"
  />
</template>
<style scoped>
.send {
  flex: none;
}
.destinations {
  gap: 4px;
  width: min(380px, 100%);
}
.destination {
  justify-content: flex-start;
  line-height: 1.45;
  text-align: left;
  gap: 12px;
  padding: 12px;
}
.destination small {
  display: block;
  color: var(--muted);
  font-weight: 400;
}
.destinations p {
  font-size: 13px;
  margin: 2px 8px 4px;
}
[role='alert'] {
  color: var(--danger);
}
@media (max-width: 1100px) {
  .send span {
    display: none;
  }
  .send {
    padding-inline: 8px;
  }
}
</style>
