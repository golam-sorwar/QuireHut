<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import AddToNote from '@/notes/links/AddToNote.vue';
import { decodeLink, excerpt, label } from '@/notes/links/place';
import { notebook } from '@/notes/notebook';
import { call } from '@/lib/bridge';
import { activeId, openReviewedTable, openTool } from '@/lib/store';
import type { DataTable } from '@/lib/data';
import { DEV_TOOLS } from '@/lib/devtools/catalogue';
import { bounds, readTable } from '@/lib/sendTo/linkedTable';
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
} from '@/lib/sendTo';
import { openAsNewSheet } from '@/spreadsheet/starting';
import { incomingLines } from '@/words/clean';
import { apiInput, reminderInput, rememberOrigin, toWord } from '@/lib/sendTo/route';
const props = defineProps<Transfer & { noteShortcut?: boolean }>();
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
const limit = computed(() => (choosing.value === 'letters' ? 1000 : 10000));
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
  if (!props.noteShortcut || !props.file || busy.value) return;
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
  if (linkOnly.value) return;
  // A new note is the task itself. An older one has a name, and perhaps a reminder, of its own.
  if (remind) reminderInput.value = { id: note.id, key, task: created ? undefined : task || title.value };
  const from = origin();
  void nextTick(() => rememberOrigin(from));
}
async function selected(refresh = false) {
  const rows =
    !refresh && (props.rows || props.table)
      ? await (props.rows ?? props.table)!()
      : linked.value && props.file
        ? await readTable(props.file, props.sheet, props.cells, false, props.reading)
        : undefined;
  const copy = checkedTable(rows);
  if (!copy) throw new RangeError();
  return copy;
}
async function chart() {
  const png = picturePayload(await props.picture!());
  if (!png) throw new RangeError();
  return png;
}
function noteText() {
  return props.literalText ? literalNote(props.literalText()) : props.text?.();
}
async function body() {
  if (props.picture) {
    const ref = await notebook<string>({ act: 'asset', data: await chart() });
    if (!/^assets\/[0-9a-f]{32}\.png$/i.test(ref)) throw Error();
    return '![Chart](' + ref + ')\n\n' + title.value;
  }
  if (hasTable.value) {
    const rows = await selected();
    return rows.length === 1 && rows[0]!.length === 1 ? plainText(rows[0]![0]!) : tableText(rows);
  }
  return noteText() ?? '';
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
      const text = asLink || props.picture || hasTable.value ? undefined : noteText();
      if (!asLink && props.literalText && text === undefined) {
        error.value = 'Select less text. The note can hold up to 2 MiB including formatting.';
        return;
      }
      const name = (task = remind ? await taskName() : undefined);
      shown.value = false;
      await nextTick();
      if (current()) add.value?.start(name, { current, text });
      return;
    }
    if (target === 'api' && props.file) {
      openTool('developer-tools', [], { utility: 'api', routeSerial: Date.now() });
      if (activeId.value === owner) throw Error();
      apiInput.value = { file: props.file, sheet: props.sheet, reading: props.reading, sourceRows };
    } else if (target === 'spreadsheet') {
      if (props.openSheet) {
        const file = await props.openSheet();
        if (!current()) {
          await call('forget', { handles: [file.handle] });
          return;
        }
        openTool('data-studio', [file]);
      } else if (found.value) {
        if (!(await openAsNewSheet(found.value, current))) return;
      } else {
        const table = await props.records!();
        if (!current()) return;
        if ('kinds' in table && table.kinds) {
          if (!(await openAsNewSheet(table, current, table.kinds))) return;
        } else openReviewedTable(table, undefined, true);
      }
    } else if (target === 'mock') {
      props.mock?.();
    } else {
      const name = title.value.slice(0, 240);
      if (target === 'letters')
        toWord({
          name,
          lettersFrom: props.file,
          letterScope: {
            sheet: /\.xlsx$/i.test(props.file!.name) ? sheet : undefined,
            rows: sourceRows,
          },
        });
      else if (target === 'linked' && props.file) {
        const { file, cells, sheet, reading } = props;
        const rows = await selected(true);
        if (!current()) return;
        const id = await call('linkFile', { handle: file.handle });
        const place = decodeLink(
          JSON.stringify({ version: 1, key: crypto.randomUUID(), id, name: file.name, cells, sheet, table: rows, reading }),
        );
        if (!current()) return;
        if (!place) throw Error();
        toWord({ name, rows, place });
      } else if (props.literalText) {
        const lines = incomingLines(props.literalText(), 'selection');
        if (!current()) return;
        if (!lines.length) {
          error.value = 'Select a shorter passage for Document Studio.';
          return;
        }
        toWord({ name, blocks: lines.map((text) => ({ text, locked: false })) });
      } else {
        const content = props.picture
          ? { picture: await chart(), markdown: name }
          : hasTable.value
            ? { rows: await selected() }
            : { markdown: props.markdown?.() ?? props.text?.() ?? '' };
        if (!current()) return;
        toWord({ name, ...content });
      }
    }
    rememberOrigin(from);
    shown.value = false;
  } catch (e) {
    error.value =
      e instanceof RangeError
        ? 'Choose up to 100 rows, 16 columns and 1,000 cells, or a smaller picture.'
        : 'Couldn’t send this selection. Check the source and try again.';
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <button
    v-if="options.length"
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
          <button
            type="button"
            v-for="dest in options"
            :key="dest"
            :disabled="busy"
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
              <small v-if="dest === 'document' && hasTable">Insert a copy of the selected cells</small>
              <small v-if="dest === 'spreadsheet' && found" class="clip">{{
                'The table ' + (found.headers.filter(Boolean).join(', ') || 'of this note')
              }}</small></span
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
