<script setup lang="ts">
import { computed, onMounted, nextTick, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Warning } from '@/bindings/Warning';
import { asError, call } from '@/lib/bridge';
import { endsIn, explain, note } from '@/lib/format';
import { lists } from '@/spreadsheet/open';
import ModalDialog from '@/components/ModalDialog.vue';
import LetterCondition, { readCondition } from './LetterCondition.vue';
import LetterRecipients from './LetterRecipients.vue';
import LetterReminder from './LetterReminder.vue';
import LetterResults, { type Result } from './LetterResults.vue';
import { paragraph as writable } from './layout';
import type { Block } from './review';

interface Scope {
  sheet?: string;
  rows?: number[];
}
interface List {
  listRevision: string;
  headers: string[];
  sheets: string[];
  sheet: string | null;
  count: number;
  recipients: { sourceRow: number; name: string; id: string; hidden: boolean }[];
  hiddenColumns: string[];
  warnings: Warning[];
}
interface Draft {
  sourceRow: number;
  lines: string[];
  missing: string[];
  omitted: number[];
  name: string;
}
const props = defineProps<{
  file?: OpenedFile;
  revision: string;
  blocks: Block[];
  index: number;
  initial?: OpenedFile;
  initialScope?: Scope;
}>();
const emit = defineEmits<{ close: []; change: [index: number, text: string] }>();
const sheet = shallowRef<OpenedFile>(),
  list = shallowRef<List>(),
  scoped = ref(false),
  included = ref(new Set<number>()),
  omissions = shallowRef<number[]>([]),
  drafts = shallowRef<Draft[]>([]);
const format = ref('docx'),
  layout = ref('combined'),
  field = ref(''),
  omit = ref(true),
  allowMissing = ref(false),
  current = ref(0);
const paragraph = ref(writable(props.blocks[props.index]) ? props.index : props.blocks.findIndex(writable));
const editor = ref<HTMLTextAreaElement>();
const message = ref(''),
  busy = ref(''),
  job = ref(''),
  stopping = ref(false);
/** What became of each letter, and where they went, so that only the ones that failed are made again. */
const results = shallowRef<Result[]>([]),
  target = shallowRef<{ grant: string; folder: boolean }>();
const failed = computed(() => results.value.filter((r) => r.state === 'failed' || r.state === 'waiting'));
const FOLDER = 'folder';
/** One file for each person, in a ZIP or in a folder. */
const apart = computed(() => layout.value === 'separate' || layout.value === FOLDER);
const draft = computed(() => drafts.value[current.value]);
const review = computed(() =>
  drafts.value.map((d, i) => ({
    ...list.value!.recipients[i]!,
    missing: d.missing,
    blank: d.lines.every((line) => !line.trim()),
  })),
);
const selected = computed(() => review.value.filter((r) => included.value.has(r.sourceRow)));
const missing = computed(() => selected.value.filter((r) => r.missing.length));
const blank = computed(() => selected.value.find((r) => r.blank));
const printable = computed(() => selected.value.length && !blank.value && (!missing.value.length || allowMissing.value));
const paragraphs = computed(() => props.blocks.flatMap((b, i) => (writable(b) ? [i] : [])));
const hiddenFields = computed(() => {
  const used = new Set<string>();
  if (apart.value) used.add(field.value);
  for (const i of paragraphs.value) {
    const text = props.blocks[i]!.text;
    const condition = readCondition(text);
    if (condition) used.add(condition[2]!);
    for (const match of text.matchAll(/\{\{([^{}]+)\}\}/g)) used.add(match[1]!.trim());
  }
  return list.value?.hiddenColumns.filter((key) => used.has(key)) ?? [];
});
const mismatch = 'The list no longer matches the selection. Choose the rows again in the spreadsheet.';
let generation = 0;
onMounted(() => {
  if (props.initial) void load(props.initial, props.initialScope?.sheet, props.initialScope);
});
function reset() {
  generation++;
  drafts.value = [];
  omissions.value = [];
  current.value = 0;
  allowMissing.value = false;
  results.value = [];
  target.value = undefined;
  message.value = '';
}
watch([format, layout, field, omit, () => props.blocks, () => props.revision, () => props.file?.handle], reset);
watch(included, () => {
  omissions.value = [];
  allowMissing.value = false;
  results.value = [];
  target.value = undefined;
  message.value = '';
});
function stale() {
  reset();
  list.value = undefined;
  message.value = 'The source changed. Open it again and preview the letters.';
}
watch(
  [() => props.initial?.handle, () => props.initial?.revision, () => props.initialScope],
  () => {
    if (scoped.value) stale();
  },
  { deep: true },
);
function failure(e: unknown) {
  const err = asError(e);
  if (err.code === 'inputChanged') return stale();
  if (err.code === 'cancelled') {
    message.value = 'Cancelled. No letters were saved.';
    return;
  }
  const p = explain(err);
  message.value = p.title + ' ' + p.next;
}
async function load(file?: OpenedFile, name?: string, scope?: Scope) {
  if (busy.value) return;
  busy.value = 'Reading the list…';
  try {
    const source = file ?? (await call('pickFiles', { many: false, kinds: ['document'], only: lists }))[0];
    if (!source) return;
    reset();
    list.value = undefined;
    sheet.value = undefined;
    scoped.value = !!scope;
    if (!endsIn(source.name, lists)) {
      message.value = 'Choose a CSV, TSV or XLSX file with column headings.';
      return;
    }
    const token = generation;
    const worksheet = endsIn(source.name, ['xlsx']) ? name : undefined;
    const next = (await call('runTool', {
      kind: 'words.list',
      handles: [source.handle],
      params: { sheet: worksheet ?? null },
    })) as List;
    if (token !== generation) return;
    const byRow = new Map(next.recipients.map((r) => [r.sourceRow, r]));
    const rows = scope?.rows;
    if (
      (worksheet !== undefined && worksheet !== next.sheet) ||
      (name !== undefined && worksheet === undefined && name !== source.name) ||
      byRow.size !== next.count ||
      (rows !== undefined && (!rows.length || new Set(rows).size !== rows.length || rows.some((r) => !byRow.has(r))))
    ) {
      message.value = mismatch;
      return;
    }
    if (rows) next.recipients = rows.map((r) => byRow.get(r)!);
    included.value = new Set(next.recipients.filter((r) => scope || !r.hidden).map((r) => r.sourceRow));
    sheet.value = source;
    list.value = next;
    field.value = next.headers.find((h) => !next.hiddenColumns.includes(h)) ?? next.headers[0] ?? '';
  } catch (e) {
    failure(e);
  } finally {
    busy.value = '';
  }
}
function insert(key: string) {
  const box = editor.value;
  if (!box) return;
  const token = '{{' + key + '}}',
    start = box.selectionStart;
  emit('change', paragraph.value, box.value.slice(0, start) + token + box.value.slice(box.selectionEnd));
  void nextTick(() => {
    box.focus();
    box.setSelectionRange(start + token.length, start + token.length);
  });
}
function request(sourceRows: number[], earlier?: OpenedFile) {
  const handles = [...(props.file ? [props.file.handle] : []), ...(earlier ? [earlier.handle] : []), sheet.value!.handle];
  return {
    handles,
    params: {
      sheet: list.value!.sheet,
      sourceRows,
      listRevision: list.value!.listRevision,
      revision: props.revision,
      // The first block owns the paper, even when it is a picture or a protected object.
      blocks: props.blocks,
      comments: false,
      // A folder gets the same letters with the same names as a ZIP.
      layout: apart.value ? 'separate' : layout.value,
      format: format.value,
      field: apart.value ? field.value : null,
      omit: omit.value,
      allowMissing: allowMissing.value,
      ...(earlier ? { resume: true } : {}),
    },
  };
}
async function preview() {
  if (busy.value || !list.value) return;
  reset();
  const token = generation;
  const rows = list.value.recipients.map((r) => r.sourceRow);
  busy.value = 'Checking ' + rows.length + ' rows…';
  try {
    const result = (await call('runTool', { kind: 'words.preview', ...request(rows) })) as Draft[];
    if (generation !== token) return;
    if (result.length !== rows.length || result.some((d, i) => d.sourceRow !== rows[i])) {
      message.value = mismatch;
      return;
    }
    drafts.value = result;
  } catch (e) {
    failure(e);
  } finally {
    busy.value = '';
  }
}
const letters = (n: number) => `${n} ${n === 1 ? 'letter' : 'letters'}`;
/** Who got no letter: the people left out by hand, and those whose letter failed. */
function finish(list: Result[], warnings: Warning[]) {
  results.value = list;
  const count = (state: Result['state']) => list.filter((r) => r.state === state).length;
  const saved = count('saved'),
    kept = count('kept'),
    done = new Set(list.filter((r) => r.state === 'saved' || r.state === 'kept').map((r) => r.sourceRow));
  if (done.size) omissions.value = review.value.map((r) => r.sourceRow).filter((row) => !done.has(row));
  message.value = [
    `Saved ${letters(saved)}.`,
    kept ? `${kept} ${kept === 1 ? 'was' : 'were'} there already and ${kept === 1 ? 'stays' : 'stay'} as before.` : '',
    count('conflict') ? `${count('conflict')} not saved, because another file has the name. Check the results.` : '',
    count('failed') ? `${count('failed')} failed.` : '',
    count('waiting') ? `${count('waiting')} not started.` : '',
    ...warnings.map((w) => note(w)),
  ]
    .filter(Boolean)
    .join(' ');
}
/** One file for all, or a ZIP. `earlier` is a ZIP of the same letters: what it has goes along, and only the rest is made. */
async function save(earlier?: OpenedFile) {
  if (busy.value || !printable.value) return;
  if (layout.value === FOLDER) return toFolder();
  const token = generation;
  const rows = selected.value.map((r) => r.sourceRow);
  omissions.value = [];
  message.value = '';
  busy.value = 'Choosing a destination…';
  try {
    const choice = await call('pickSave', {
      name:
        (layout.value === 'labels' ? 'Labels' : earlier ? 'Letters (continued)' : 'Letters') +
        '.' +
        (layout.value === 'separate' ? 'zip' : format.value),
    });
    if (!choice || token !== generation || !printable.value) return;
    job.value = choice.grant;
    busy.value = 'Creating ' + letters(rows.length) + '…';
    const result = (await call('runTool', {
      kind: 'words.letters',
      saveGrant: choice.grant,
      ...request(rows, earlier),
    })) as { count: number; warnings: Warning[]; results?: Result[] };
    if (token !== generation) return;
    target.value = { grant: choice.grant, folder: false };
    const names = new Map(drafts.value.map((d) => [d.sourceRow, d.name]));
    finish(
      result.results ?? rows.map((sourceRow) => ({ sourceRow, name: names.get(sourceRow) ?? '', state: 'saved' })),
      result.warnings,
    );
  } catch (e) {
    failure(e);
  } finally {
    job.value = '';
    busy.value = '';
    stopping.value = false;
  }
}
/** One letter after the other. What is saved stays, whatever happens to the next one. */
async function toFolder(grant?: string) {
  const token = generation;
  // With a second try, only those that are missing are asked for.
  const rows = grant ? failed.value.map((r) => r.sourceRow) : selected.value.map((r) => r.sourceRow);
  const before = grant ? results.value : [];
  omissions.value = [];
  message.value = '';
  busy.value = 'Choosing a folder…';
  const names = new Map(drafts.value.map((d) => [d.sourceRow, d.name]));
  const now = new Map(before.map((r) => [r.sourceRow, r]));
  for (const row of rows) now.set(row, { sourceRow: row, name: names.get(row) ?? '', state: 'waiting' });
  const warnings: Warning[] = [];
  try {
    const to = grant ?? (await call('pickFolder'))?.grant;
    if (!to || token !== generation || !printable.value) return;
    target.value = { grant: to, folder: true };
    job.value = FOLDER;
    for (const [i, row] of rows.entries()) {
      if (stopping.value) break;
      busy.value = `Creating letter ${i + 1} of ${rows.length}…`;
      const { handles, params } = request([row]);
      const one = now.get(row)!;
      try {
        const made = (await call('runTool', {
          kind: 'words.draft',
          handles,
          params: { act: 'letter', grant: to, name: one.name, letter: params },
        })) as { state: 'saved' | 'kept' | 'conflict'; problem?: string | null; warnings?: Warning[] };
        now.set(row, { ...one, state: made.state, problem: made.problem ?? null });
        for (const w of made.warnings ?? [])
          if (warnings.length < 32 && !warnings.some((x) => note(x) === note(w))) warnings.push(w);
      } catch (e) {
        const err = asError(e);
        // The other letters would come from another list than the reviewed one.
        if (err.code === 'inputChanged' && token === generation) {
          const saved = [...now.values()].filter((r) => r.state === 'saved').length;
          stale();
          if (saved) message.value += ` ${letters(saved)} ${saved === 1 ? 'was' : 'were'} already saved.`;
          return;
        }
        const p = explain(err);
        now.set(row, { ...one, state: 'failed', problem: p.title + ' ' + p.next });
      }
      if (token !== generation) return;
      results.value = [...now.values()];
    }
    finish([...now.values()], warnings);
    if (stopping.value) message.value = 'Stopped. ' + message.value;
  } catch (e) {
    failure(e);
  } finally {
    job.value = '';
    busy.value = '';
    stopping.value = false;
  }
}
/** Goes on with a ZIP from before, also from an earlier day. That file is only read. */
async function resume() {
  if (busy.value || !printable.value) return;
  const token = generation;
  busy.value = 'Choosing the earlier ZIP…';
  let earlier: OpenedFile | undefined;
  try {
    [earlier] = await call('pickFiles', { many: false, kinds: ['file'], only: ['zip'] });
  } catch (e) {
    failure(e);
  } finally {
    busy.value = '';
  }
  if (earlier && token === generation) await save(earlier);
}
/** Makes only the letters that failed. */
async function retry() {
  const to = target.value;
  if (busy.value || !to) return;
  if (to.folder) return toFolder(to.grant);
  const token = generation;
  busy.value = 'Reading the saved ZIP…';
  let earlier: OpenedFile | undefined;
  try {
    earlier = (await call('runTool', {
      kind: 'words.draft',
      handles: [],
      params: { act: 'saved', grant: to.grant },
    })) as OpenedFile;
  } catch (e) {
    failure(e);
  } finally {
    busy.value = '';
  }
  if (earlier && token === generation) await save(earlier);
}
async function cancel() {
  if (!job.value || stopping.value) return;
  stopping.value = true;
  // The letter that is being made is finished first.
  if (job.value === FOLDER) return;
  try {
    await call('runTool', { kind: 'devtools.cancelSheet', handles: [], params: { job: job.value } });
  } catch (e) {
    failure(e);
  } finally {
    stopping.value = false;
  }
}
onBeforeUnmount(() => {
  generation++;
  void cancel();
});
</script>
<template>
  <ModalDialog wide title="Letters from a list" @close="!busy && emit('close')">
    <div class="letters" :class="{ reviewing: !!draft }">
      <div class="options scroll">
        <button class="btn" :disabled="!!busy" @click="load()">Choose spreadsheet</button>
        <template v-if="list">
          <p>{{ sheet?.name }} · {{ list.recipients.length }} of {{ list.count }} rows</p>
          <p v-if="scoped && list.sheet">Sheet: {{ list.sheet }}</p>
          <small>Saved version {{ list.listRevision.slice(0, 8) }}</small>
          <label v-if="!scoped && list.sheets.length > 1"
            >Sheet<select
              class="input"
              aria-label="Sheet"
              :disabled="!!busy"
              :value="list.sheet"
              @change="load(sheet, ($event.target as HTMLSelectElement).value)"
            >
              <option v-for="name in list.sheets" :key="name">{{ name }}</option>
            </select></label
          >
          <p v-for="(w, i) in list.warnings" :key="i">{{ note(w) }}</p>
          <fieldset :disabled="!!busy">
            <legend>Place fields</legend>
            <label
              >Paragraph<select v-model="paragraph" class="input" aria-label="Paragraph">
                <option v-for="(b, i) in blocks" :key="i" :disabled="!writable(b)" :value="i">
                  {{ i + 1 }} · {{ b.text.slice(0, 40) || 'Blank' }}
                </option>
              </select></label
            >
            <textarea
              ref="editor"
              :value="blocks[paragraph]?.text"
              class="input"
              aria-label="Letter paragraph"
              rows="4"
              @input="emit('change', paragraph, ($event.target as HTMLTextAreaElement).value)"
            />
            <div class="fields">
              <button v-for="key in list.headers" :key="key" class="btn" @click="insert(key)">
                {{ key }}{{ list.hiddenColumns.includes(key) ? ' (hidden)' : '' }}
              </button>
            </div>
            <LetterCondition
              v-if="writable(blocks[paragraph])"
              :key="paragraph"
              :text="blocks[paragraph]!.text"
              :headers="list.headers"
              :hidden="list.hiddenColumns"
              @change="emit('change', paragraph, $event)"
            />
            <label><input v-model="omit" type="checkbox" /> Leave out paragraphs with missing values</label>
            <label
              >Output<select v-model="layout" class="input" aria-label="Output">
                <option value="combined">One document</option>
                <option value="separate">One per person in a ZIP</option>
                <option value="folder">One per person in a folder</option>
                <option value="labels">Labels in two columns</option>
              </select></label
            >
            <label v-if="apart"
              >Name files by<select v-model="field" class="input" aria-label="Name files by">
                <option v-for="h in list.headers" :key="h" :value="h">{{ h }}</option>
              </select></label
            >
            <p v-if="layout === 'folder'">
              A file that is in the folder already stays as it is. After a stop, choose the same folder to go on.
            </p>
            <p v-else-if="layout === 'separate'">
              “Continue a ZIP” makes only the letters that an earlier ZIP does not have, and saves a new file.
            </p>
            <label
              >Format<select v-model="format" class="input" aria-label="Letter format">
                <option value="docx">Word</option>
                <option value="pdf">PDF</option>
              </select></label
            >
          </fieldset>
        </template>
        <p class="muted" v-else>Choose an XLSX, CSV or TSV file with headings. Use up to 1,000 recipients.</p>
      </div>
      <LetterRecipients v-if="draft" v-model="included" v-model:current="current" :rows="review" :busy="!!busy" />
      <section class="sample scroll">
        <LetterResults v-if="results.length" :results="results" :folder="!!target?.folder" />
        <h3>Letter preview</h3>
        <p v-if="layout === 'labels'">Labels use plain text in two columns, without the document’s design.</p>
        <p v-else>
          This preview shows the words only. Letters keep your paper, text styles, simple headers and footers, and logos. Pictures
          may be reduced.
        </p>
        <p>Tables, protected text, hidden paragraphs, links, footnotes and review marks are left out.</p>
        <p v-if="hiddenFields.length"><strong>Hidden columns used:</strong> {{ hiddenFields.join(', ') }}</p>
        <template v-if="draft">
          <div class="pager">
            <button class="btn" :disabled="!current" @click="current--">Previous</button>
            <select v-model="current" class="input" aria-label="Preview row">
              <option v-for="(d, i) in drafts" :key="i" :value="i">Row {{ d.sourceRow }}</option>
            </select>
            <button class="btn" :disabled="current + 1 >= drafts.length" @click="current++">Next</button>
          </div>
          <p v-if="!included.has(draft.sourceRow)">Not included in output.</p>
          <small v-if="apart">{{ draft.name }}</small>
          <p v-if="draft.omitted.length">Omitted paragraphs: {{ draft.omitted.map((p) => paragraphs[p - 1]! + 1).join(', ') }}</p>
          <article>
            <p v-for="(line, i) in draft.lines" :key="i">{{ line }}</p>
          </article>
          <p v-if="blank">Row {{ blank.sourceRow }} gives an empty letter. Untick the row or add text.</p>
          <section v-if="missing.length">
            <h4>Missing values · {{ missing.length }} included</h4>
            <label v-if="!blank"
              ><input v-model="allowMissing" type="checkbox" aria-label="Continue with missing values" :disabled="!!busy" />
              Continue with missing values</label
            >
          </section>
        </template>
        <template v-else
          ><p class="muted">Insert a column name at the cursor. Preview every row and check missing values before saving.</p>
          <article>
            <p v-for="(block, i) of blocks.filter(writable)" :key="i">{{ block.text }}</p>
          </article></template
        >
      </section>
    </div>
    <div class="foot">
      <span role="status">{{ busy || message }}</span>
      <button v-if="job" class="btn" :disabled="stopping" @click="cancel">Cancel</button>
      <template v-else>
        <LetterReminder v-if="list && omissions.length" :rows="omissions" :revision="list.listRevision" />
        <button class="btn" :disabled="!!busy" @click="emit('close')">Back to document</button>
        <button v-if="list" class="btn" :disabled="!!busy" @click="preview">Preview letters</button>
        <button v-if="draft && layout === 'separate'" class="btn" :disabled="!!busy || !printable" @click="resume">
          Continue a ZIP
        </button>
        <button v-if="failed.length && target" class="btn" :disabled="!!busy || !printable" @click="retry">
          Retry {{ failed.length }} missing
        </button>
        <button v-if="draft" class="btn primary" :disabled="!!busy || !printable" @click="save()">
          Create {{ selected.length }} {{ selected.length === 1 ? 'letter' : 'letters' }}
        </button>
      </template>
    </div>
  </ModalDialog>
</template>
<style scoped>
.letters {
  display: grid;
  grid-template-columns: minmax(265px, 36%) 1fr;
  gap: var(--gap-3);
  min-height: 0;
  flex: 1;
}
.reviewing {
  grid-template-columns: minmax(230px, 26%) minmax(320px, 38%) minmax(0, 1fr);
}
.options,
.sample {
  min-width: 0;
  overflow: auto;
  overflow-wrap: anywhere;
  padding: 12px;
}
.sample {
  background: var(--sunken);
  border-radius: 8px;
}
article {
  white-space: pre-wrap;
  background: var(--panel);
  padding: 24px;
  min-height: 140px;
  border: 1px solid var(--line);
  margin: 12px 0;
  font: 15px/1.6 var(--font);
}
p {
  margin: 8px 0;
}
fieldset {
  padding: 0;
  border: none;
  min-width: 0;
}
legend,
h3,
h4 {
  font-size: 14px;
  font-weight: 600;
}
label {
  display: block;
  margin: 8px 0;
}
label .input,
textarea {
  width: 100%;
  resize: none;
  margin-top: 4px;
}
.pager select {
  width: auto;
  flex: 1;
}
.fields,
.foot,
.pager {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.fields {
  max-height: 100px;
  overflow: auto;
}
.foot {
  justify-content: flex-end;
  padding: 12px 0 0;
}
.foot span {
  flex: 1;
}
@media (max-width: 940px) {
  .letters {
    display: block;
    overflow: auto;
  }
  .sample {
    margin-top: 12px;
  }
  .foot span {
    flex-basis: 100%;
  }
}
</style>
