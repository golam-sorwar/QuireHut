<script setup lang="ts">
import { computed, onMounted, nextTick, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Warning } from '@/bindings/Warning';
import { asError, call } from '@/lib/bridge';
import { endsIn, explain, note } from '@/lib/format';
/** Spreadsheets whose rows another tool can read as a list. */
const lists = ['xlsx', 'csv', 'tsv'];
import ModalDialog from '@/components/ModalDialog.vue';
import { paragraph as writable } from './layout';
import type { Block } from './review';

interface List {
  listRevision: string;
  headers: string[];
  sheets: string[];
  sheet: string | null;
  count: number;
  warnings: Warning[];
}
interface Draft {
  sourceRow: number;
  lines: string[];
  missing: string[];
  name: string;
}
const props = defineProps<{ file?: OpenedFile; revision: string; blocks: Block[]; index: number; initial?: OpenedFile }>();
const emit = defineEmits<{ close: []; change: [index: number, text: string] }>();
const sheet = shallowRef<OpenedFile>(),
  list = shallowRef<List>(),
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
const draft = computed(() => drafts.value[current.value]);
const missing = computed(() => drafts.value.filter((d) => d.missing.length));
const blank = computed(() => drafts.value.filter((d) => d.lines.every((line) => !line.trim())));
const printable = computed(() => drafts.value.length && !blank.value.length && (!missing.value.length || allowMissing.value));
onMounted(() => {
  if (props.initial) void load(props.initial);
});
function reset() {
  drafts.value = [];
  current.value = 0;
  allowMissing.value = false;
  message.value = '';
}
watch([format, layout, field, omit, () => props.blocks], reset);
function failure(e: unknown) {
  const err = asError(e);
  if (err.code === 'cancelled') {
    message.value = 'Cancelled. No letters were saved.';
    return;
  }
  const p = explain(err);
  message.value = p.title + ' ' + p.next;
}
async function load(file?: OpenedFile, name?: string) {
  if (busy.value) return;
  busy.value = 'Reading the list…';
  try {
    const source = file ?? (await call('pickFiles', { many: false, kinds: ['document'], only: lists }))[0];
    if (!source) return;
    reset();
    list.value = undefined;
    sheet.value = undefined;
    if (!endsIn(source.name, lists)) {
      message.value = 'Choose a CSV, TSV or XLSX file with column headings.';
      return;
    }
    const next = (await call('runTool', {
      kind: 'words.list',
      handles: [source.handle],
      params: { sheet: name ?? null },
    })) as List;
    sheet.value = source;
    list.value = next;
    field.value = next.headers[0] ?? '';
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
function request() {
  const handles = [...(props.file ? [props.file.handle] : []), sheet.value!.handle];
  return {
    handles,
    params: {
      sheet: list.value!.sheet,
      listRevision: list.value!.listRevision,
      revision: props.revision,
      blocks: props.blocks.filter(writable),
      comments: false,
      layout: layout.value,
      format: format.value,
      field: layout.value === 'separate' ? field.value : null,
      omit: omit.value,
      allowMissing: allowMissing.value,
    },
  };
}
async function preview() {
  if (busy.value || !list.value) return;
  reset();
  busy.value = 'Checking ' + list.value.count + ' rows…';
  try {
    drafts.value = (await call('runTool', { kind: 'words.preview', ...request() })) as Draft[];
  } catch (e) {
    failure(e);
  } finally {
    busy.value = '';
  }
}
async function save() {
  if (busy.value || !printable.value) return;
  message.value = '';
  busy.value = 'Choosing a destination…';
  try {
    const choice = await call('pickSave', {
      name: (layout.value === 'labels' ? 'Labels.' : 'Letters.') + (layout.value === 'separate' ? 'zip' : format.value),
    });
    if (!choice) return;
    job.value = choice.grant;
    busy.value = 'Creating ' + drafts.value.length + ' letters…';
    const result = (await call('runTool', { kind: 'words.letters', saveGrant: choice.grant, ...request() })) as {
      count: number;
      warnings: Warning[];
    };
    message.value = 'Saved ' + result.count + ' letters. ' + result.warnings.map((w) => note(w)).join(' ');
  } catch (e) {
    failure(e);
  } finally {
    job.value = '';
    busy.value = '';
    stopping.value = false;
  }
}
async function cancel() {
  if (!job.value || stopping.value) return;
  stopping.value = true;
  try {
    await call('runTool', { kind: 'devtools.cancelSheet', handles: [], params: { job: job.value } });
  } catch (e) {
    failure(e);
  } finally {
    stopping.value = false;
  }
}
onBeforeUnmount(() => void cancel());
</script>
<template>
  <ModalDialog wide title="Letters from a list" @close="!busy && emit('close')">
    <div class="letters">
      <div class="options scroll">
        <button class="btn" :disabled="!!busy" @click="load()">Choose spreadsheet</button>
        <template v-if="list">
          <p>{{ sheet?.name }} · {{ list.count }} rows</p>
          <label v-if="list.sheets.length > 1"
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
              <button v-for="key in list.headers" :key="key" class="btn" @click="insert(key)">{{ key }}</button>
            </div>
            <label><input v-model="omit" type="checkbox" /> Leave out paragraphs with missing values</label>
            <label
              >Output<select v-model="layout" class="input" aria-label="Output">
                <option value="combined">One document</option>
                <option value="separate">One per person in a ZIP</option>
                <option value="labels">Labels in two columns</option>
              </select></label
            >
            <label v-if="layout === 'separate'"
              >Name files by<select v-model="field" class="input" aria-label="Name files by">
                <option v-for="h in list.headers" :key="h" :value="h">{{ h }}</option>
              </select></label
            >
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
      <section class="sample scroll">
        <h3>Letter preview</h3>
        <p>
          Letters use the current text and paragraph breaks. Formatting, tables, pictures, protected objects and review marks are
          left out.
        </p>
        <template v-if="draft">
          <div class="pager">
            <button class="btn" :disabled="!current" @click="current--">Previous</button>
            <select v-model="current" class="input" aria-label="Preview row">
              <option v-for="(d, i) in drafts" :key="i" :value="i">Row {{ d.sourceRow }}</option>
            </select>
            <button class="btn" :disabled="current + 1 >= drafts.length" @click="current++">Next</button>
          </div>
          <small v-if="layout === 'separate'">{{ draft.name }}</small>
          <article>
            <p v-for="(line, i) in draft.lines" :key="i">{{ line }}</p>
          </article>
          <section v-if="missing.length">
            <h4>Missing values</h4>
            <div class="missing scroll">
              <button v-for="d in missing" :key="d.sourceRow" class="btn" @click="current = drafts.indexOf(d)">
                Row {{ d.sourceRow }} · {{ d.missing.join(', ') }}
              </button>
            </div>
            <p v-if="blank.length">Row {{ blank[0]!.sourceRow }} gives an empty letter. Add text or complete the list.</p>
            <label v-else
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
        <button class="btn" :disabled="!!busy" @click="emit('close')">Back to document</button>
        <button v-if="list" class="btn" :disabled="!!busy" @click="preview">Preview letters</button>
        <button v-if="draft" class="btn primary" :disabled="!!busy || !printable" @click="save">
          Create {{ drafts.length }} letters
        </button>
      </template>
    </div>
  </ModalDialog>
</template>
<style scoped>
.letters {
  display: grid;
  grid-template-columns: minmax(265px, 36%) 1fr;
  gap: 20px;
  min-height: 0;
  max-height: 62vh;
}
.options,
.sample {
  min-width: 0;
  overflow: auto;
  overflow-wrap: anywhere;
  padding: 10px;
}
.sample {
  background: var(--sunken);
  border-radius: 8px;
  padding: 20px;
}
article {
  white-space: pre-wrap;
  background: var(--panel);
  padding: 24px;
  min-height: 140px;
  border: 1px solid var(--line);
  margin: 14px 0;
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
  font-size: 15px;
  font-weight: 600;
}
label {
  display: block;
  margin: 10px 0;
}
label .input,
textarea {
  width: 100%;
  resize: none;
  margin-top: 5px;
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
  gap: 6px;
  flex-wrap: wrap;
}
.fields,
.missing {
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
@media (max-width: 720px) {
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
