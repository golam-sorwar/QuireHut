<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, reactive, ref, shallowRef, watch } from 'vue';
import type { DataTable } from '@/bindings/DataTable';
import AppIcon from '@/components/AppIcon.vue';
import SidePanel from '@/components/work/SidePanel.vue';
import { AppError, call } from '@/lib/bridge';
import { defaultImportOptions, invokeDataCommand, phoneCountryCode, type TransformStep } from '@/lib/data';
import { endsIn } from '@/lib/format';
import { lists } from './open';
import { readFailure, summary, content } from './read';
import { headings, origins, sheetTable } from './save';
import { actions, actionSteps, changes, editFields, history, label, type Draft } from './clean';
import { sheetView, type SheetView } from './view';
import type { WorkbookSummary } from '@/bindings/WorkbookSummary';
import type { OpenedFile } from '@/bindings/OpenedFile';

const props = defineProps<{ view: SheetView }>();
const headers = computed(() => headings(props.view));
const draft = reactive<Draft>({
  op: 'remove-duplicates',
  column: '',
  second: '',
  target: 'Joined',
  split: 'First, Last',
  delimiter: ' ',
  separator: ' ',
  find: '',
  replace: '',
  caseSensitive: false,
  date: 'auto',
  country: phoneCountryCode(),
  keepLast: false,
});
const busy = ref(false),
  error = ref(''),
  status = ref('');
const steps = shallowRef<TransformStep[]>([]);
const disabled = shallowRef(new Set<TransformStep>());
const enabled = computed(() => steps.value.filter((s) => !disabled.value.has(s)));
const editing = ref<number>();
const actionField = ref<HTMLSelectElement>();
type Preview = ReturnType<typeof changes> & { before: DataTable; after: DataTable; steps: TransformStep[] };
const preview = shallowRef<Preview>();
let initial = props.view.table;
const applyButton = ref<HTMLButtonElement>(),
  reviewButton = ref<HTMLButtonElement>();
let base: DataTable | undefined;
let revision = 0;
const another = shallowRef<{ file: OpenedFile; book: WorkbookSummary }>();
const sheetName = ref('');
function dismiss() {
  revision++;
  another.value = undefined;
  if (preview.value && props.view.preview === preview.value.preview) props.view.preview = null;
  if (preview.value && props.view.mark === preview.value.mark) props.view.mark = null;
  preview.value = undefined;
  error.value = '';
  status.value = '';
}
watch(
  () => props.view,
  (view, prior) => {
    if (prior && preview.value && prior.preview === preview.value.preview) prior.preview = null;
    if (prior && preview.value && prior.mark === preview.value.mark) prior.mark = null;
    dismiss();
    const stored = history(view).get(view.sheet.name);
    initial = view.table;
    base = stored?.original;
    steps.value = stored?.steps ?? [];
    disabled.value = stored?.disabled ?? new Set();
    editing.value = undefined;
    if (stored) {
      view.table = stored.table;
      // The steps were saved with their changes. A returning person sees them again
      // without running anything, from the same tables that were checked before.
      // The callback runs later, so the guarded tables are held in locals.
      const original = stored.original,
        table = stored.table;
      if (original && table && stored.steps.length) {
        void nextTick(() => {
          if (props.view !== view || busy.value || preview.value) return;
          const diff = changes(original, table, stored.steps, view.columns);
          if (!diff.count) return;
          preview.value = { ...diff, before: original, after: table, steps: stored.steps };
          view.mark = diff.mark;
          view.preview = diff.preview;
          status.value = diff.count.toLocaleString() + (diff.count === 1 ? ' row changed.' : ' rows changed.');
        });
      }
    }
  },
  { immediate: true, flush: 'sync' },
);
function remember() {
  const view = props.view;
  if (base && steps.value.length)
    history(view).set(view.sheet.name, { original: base, table: view.table, steps: steps.value, disabled: disabled.value });
  else history(view).delete(view.sheet.name);
}
watch(
  () => props.view.panel,
  () => (editing.value = undefined),
);
watch([draft, () => props.view.heading, () => props.view.panel], dismiss, { flush: 'sync' });
watch(
  [headers, () => props.view.panel],
  ([names, panel]) => {
    if (panel !== 'clean') return;
    if (!names.includes(draft.column)) {
      draft.column = names[props.view.selection.firstColumn - 1] ?? names[0] ?? '';
    }
    if (!names.includes(draft.second) || draft.second === draft.column)
      draft.second = names.find((n) => n !== draft.column) ?? '';
  },
  { immediate: true },
);
watch(
  () => draft.column,
  (name) => {
    if (draft.second === name) draft.second = headers.value.find((n) => n !== name) ?? '';
  },
);
onBeforeUnmount(dismiss);

async function run(work: (current: () => boolean) => Promise<void>) {
  if (busy.value) return;
  dismiss();
  const token = revision;
  const current = () => revision === token;
  busy.value = true;
  try {
    await work(current);
  } catch (e) {
    if (current()) error.value = e instanceof Error && !(e instanceof AppError) ? e.message : readFailure(e);
  } finally {
    busy.value = false;
  }
}
function transform(table: DataTable, recipe: TransformStep[]) {
  return invokeDataCommand<DataTable>('dataTransform', { table, steps: recipe });
}
function prepare(load = false) {
  return run(async (current) => {
    let recipe: TransformStep[];
    if (load) {
      const [file] = await call('pickFiles', { many: false, kinds: ['file'], only: ['json'] });
      if (!file || !current()) return;
      const profile = await invokeDataCommand<{ steps?: TransformStep[] }>('dataLoadProfile', { handle: file.handle });
      if (!current()) return;
      if (!profile?.steps?.length) throw Error('Choose a file made with Save steps.');
      recipe = profile.steps;
    } else recipe = actionSteps(draft);
    if (steps.value.length + recipe.length - (editing.value == null ? 0 : 1) > 64)
      throw Error('A set of steps can have up to 64 actions. Save the copy first.');
    if (recipe.some((s) => s.op === 'join' || s.op === 'append'))
      throw Error('These steps use two tables. Load them in Compare.');
    const view = props.view;
    const before = sheetTable(view);
    const replace = editing.value;
    const revised = steps.value.slice();
    if (replace != null) revised.splice(replace, 1, ...recipe);
    const after =
      base && replace != null
        ? await transform(
            base,
            revised.filter((s) => !disabled.value.has(s)),
          )
        : await transform(before, recipe);
    if (!current()) return;
    const diff = changes(before, after, recipe, view.columns);
    if (!diff.count && replace == null) {
      status.value = 'No rows would change.';
      return;
    }
    preview.value = { ...diff, before, after, steps: recipe };
    view.mark = diff.mark;
    view.preview = diff.preview;
    void nextTick(() => applyButton.value?.focus());
    for (const [i, row] of view.rows.entries()) {
      const j = view.columns.findIndex((c) => diff.mark(row, c));
      if (j >= 0) {
        view.grid?.select(i + 1, j + 1);
        break;
      }
    }
  });
}
function apply() {
  const review = preview.value;
  if (!review || busy.value) return;
  base ??= review.before;
  dismiss();
  const next = steps.value.slice();
  next.splice(editing.value ?? next.length, editing.value == null ? 0 : 1, ...review.steps);
  steps.value = next;
  editing.value = undefined;
  props.view.table = review.after;
  remember();
  void nextTick(() => reviewButton.value?.focus());
  status.value = review.count.toLocaleString() + (review.count === 1 ? ' row changed.' : ' rows changed.');
}
function revise(next: TransformStep[], off: Set<TransformStep>, note: string) {
  const original = base;
  if (!original) return;
  editing.value = undefined;
  return run(async (current) => {
    const active = next.filter((s) => !off.has(s));
    const table = active.length ? await transform(original, active) : initial;
    if (!current()) return;
    props.view.table = table;
    steps.value = next;
    disabled.value = new Set(next.filter((s) => off.has(s)));
    if (!next.length) base = undefined;
    remember();
    status.value = note;
  });
}
function undo() {
  if (!steps.value.length) return;
  return revise(steps.value.slice(0, -1), disabled.value, 'Undid the last step.');
}
function move(i: number, by: number) {
  const next = steps.value.slice();
  const step = next.splice(i, 1)[0]!;
  next.splice(i + by, 0, step);
  return revise(next, disabled.value, 'Reordered the steps.');
}
function switchStep(s: TransformStep, event: Event) {
  const box = event.target as HTMLInputElement;
  // Leave the previous setting visible until the complete sequence succeeds.
  box.checked = !disabled.value.has(s);
  const off = new Set(disabled.value);
  if (off.has(s)) off.delete(s);
  else off.add(s);
  return revise(steps.value, off, 'Updated the working copy.');
}
function edit(i: number) {
  dismiss();
  editing.value = i;
  Object.assign(draft, editFields(steps.value[i]!));
  void nextTick(() => actionField.value?.focus());
}
function save() {
  return run(async (current) => {
    const dest = await call('pickSave', { name: props.view.book.name.replace(/\.(xlsx|[ct]sv)$/i, '') + '-steps.json' });
    if (!dest || !current()) return;
    await invokeDataCommand('dataSaveProfile', {
      origins: origins(props.view),
      grant: dest.grant,
      profile: { version: 1, steps: enabled.value },
    });
    if (current()) status.value = 'Steps saved.';
  });
}
function repeat(choice = another.value) {
  const selected = sheetName.value;
  return run(async (current) => {
    const left = props.view.table;
    if (!left || !enabled.value.length) return;
    let next = choice;
    if (!next) {
      const [file] = await call('pickFiles', { many: false, kinds: ['document'], only: lists });
      if (!current() || !file) return;
      if (file.error) throw file.error;
      if (!file.handle || !endsIn(file.name, lists)) throw Error('Choose a CSV, TSV or XLSX file.');
      const book = await summary(file);
      if (!current()) return;
      next = { file, book };
      const sheets = book.sheets.filter((s) => !s.hidden);
      if (sheets.length > 1) {
        another.value = next;
        sheetName.value = sheets.find((s) => s.name === props.view.sheet.name)?.name ?? sheets[0]!.name;
        return;
      }
    }
    const { file, book } = next;
    const info = book.sheets.find((s) => !s.hidden && (!choice || s.name === selected));
    if (!info) throw Error('Choose a workbook with a visible sheet.');
    const { sheet, table } = await content(file, info.name, defaultImportOptions());
    if (!current()) return;
    const other = sheetView(props.view.id, file, book, info, sheet, undefined, table);
    const right = await transform(sheetTable(other), enabled.value);
    if (!current() || left !== props.view.table) return;
    props.view.partner = { file, table: right };
    props.view.compare = left;
    props.view.panel = null;
  });
}
function key(event: KeyboardEvent) {
  if ((event.ctrlKey || event.metaKey) && event.key === 'z' && !(event.target instanceof HTMLInputElement)) {
    event.preventDefault();
    void undo();
  }
}
</script>
<template>
  <SidePanel v-if="view.panel === 'clean'" title="Clean" @close="view.panel = null">
    <div class="stack" :aria-busy="busy" @keydown="key">
      <p class="hint">
        Changes apply to all rows below heading row {{ view.heading }}, including filtered rows. The original stays unchanged.
      </p>
      <div v-if="editing != null" class="row">
        <strong class="grow">Edit step {{ editing + 1 }}</strong
        ><button
          class="btn quiet"
          @click="
            dismiss();
            editing = undefined;
          "
        >
          Cancel edit
        </button>
      </div>
      <form class="stack" @submit.prevent="prepare()">
        <label class="stack"
          >Action
          <select ref="actionField" class="select" aria-label="Action" v-model="draft.op" :disabled="busy">
            <option v-for="(text, op) in actions" :key="op" :value="op">{{ text }}</option>
          </select>
        </label>
        <label class="stack"
          >Column
          <select class="select" aria-label="Column" v-model="draft.column" :disabled="busy" required>
            <option v-for="name in headers" :key="name" :value="name">{{ name }}</option>
          </select>
        </label>
        <label v-if="draft.op === 'remove-duplicates'" class="stack"
          >Keep
          <select class="select" aria-label="Keep" v-model="draft.keepLast">
            <option :value="false">First matching row</option>
            <option :value="true">Last matching row</option>
          </select>
        </label>
        <template v-else-if="draft.op === 'split-column'">
          <label class="stack">Split at<input aria-label="Split at" class="input" v-model="draft.delimiter" required /></label>
          <label class="stack"
            >Column names, separated by commas<input aria-label="Column names" class="input" v-model="draft.split" required
          /></label>
        </template>
        <template v-else-if="draft.op === 'merge-columns'">
          <label class="stack"
            >Second column<select class="select" aria-label="Second column" v-model="draft.second" required>
              <option v-for="name in headers.filter((n) => n !== draft.column)" :key="name" :value="name">{{ name }}</option>
            </select></label
          >
          <label class="stack">Between values<input aria-label="Between values" class="input" v-model="draft.separator" /></label>
          <label class="stack"
            >Joined column<input aria-label="Joined column" class="input" v-model="draft.target" required
          /></label>
        </template>
        <label v-else-if="draft.op === 'normalize-date'" class="stack"
          >Date order
          <select aria-label="Date order" class="select" v-model="draft.date">
            <option value="auto">Automatic</option>
            <option value="ymd">Year, month, day</option>
            <option value="mdy">Month, day, year</option>
            <option value="dmy">Day, month, year</option>
          </select>
        </label>
        <label v-else-if="draft.op === 'normalize-phone'" class="stack"
          >Country code
          <input aria-label="Country code" class="input" v-model="draft.country" required />
        </label>
        <template v-else-if="draft.op === 'find-replace'">
          <label class="stack">Find<input aria-label="Find" class="input" v-model="draft.find" required /></label>
          <label class="stack">Replace with<input aria-label="Replace with" class="input" v-model="draft.replace" /></label>
          <label class="row"><input type="checkbox" v-model="draft.caseSensitive" />Match case</label>
        </template>
        <button ref="reviewButton" v-if="!preview" class="btn primary" type="submit" :disabled="busy || !headers.length">
          Preview changes
        </button>
      </form>
      <div v-if="preview" class="preview stack">
        <p>{{ preview.steps.map(label).join(' → ') }}</p>
        <p role="status">
          {{ preview.count.toLocaleString() }} {{ preview.count === 1 ? 'row' : 'rows' }} would change. Affected cells are
          outlined.
        </p>
        <p v-if="preview.example" class="example">
          Row {{ preview.example.row }} · {{ preview.example.from || 'Empty' }} → {{ preview.example.to || 'Empty' }}
        </p>
        <p v-for="warning in preview.after.warnings" :key="warning.code" class="hint">{{ warning.detail }}</p>
        <button ref="applyButton" class="btn primary" type="button" @click="apply">
          <template v-if="preview.count"
            >Apply {{ preview.count.toLocaleString() }} {{ preview.count === 1 ? 'change' : 'changes' }}</template
          >
          <template v-else>Update step</template>
        </button>
        <button class="btn quiet" type="button" @click="dismiss">Cancel preview</button>
      </div>
      <p v-if="status" role="status">{{ status }}</p>
      <p v-if="error" role="alert">{{ error }}</p>
      <div v-if="steps.length" class="stack history">
        <ol>
          <li v-for="(step, i) in steps" :key="i" class="row">
            <input
              type="checkbox"
              :aria-label="'Enable step ' + (i + 1)"
              :checked="!disabled.has(step)"
              :disabled="busy"
              @change="switchStep(step, $event)"
            />
            <span class="grow" :class="{ muted: disabled.has(step) }">{{ label(step) }}</span>
            <button
              v-if="editFields(step) && !disabled.has(step)"
              class="btn quiet"
              :disabled="busy"
              :aria-label="'Edit step ' + (i + 1)"
              @click="edit(i)"
            >
              Edit
            </button>
            <button
              v-if="i > 0"
              class="icon-btn"
              :disabled="busy"
              :aria-label="'Move step ' + (i + 1) + ' up'"
              :title="'Move step ' + (i + 1) + ' up'"
              @click="move(i, -1)"
            >
              <AppIcon name="up" :size="16" />
            </button>
            <button
              v-if="i + 1 < steps.length"
              class="icon-btn"
              :disabled="busy"
              :aria-label="'Move step ' + (i + 1) + ' down'"
              :title="'Move step ' + (i + 1) + ' down'"
              @click="move(i, 1)"
            >
              <AppIcon name="down" :size="16" />
            </button>
          </li>
        </ol>
        <p v-if="disabled.size" class="hint">Only enabled steps are saved and repeated.</p>
        <div class="row wrap">
          <button class="btn" type="button" :disabled="busy" @click="undo">Undo</button>
          <button class="btn" type="button" :disabled="busy || !enabled.length" @click="save">Save steps</button>
        </div>
      </div>
      <div v-if="enabled.length && !preview && editing == null" class="stack">
        <p class="hint">Repeat these steps and compare both cleaned tables. Both files stay unchanged.</p>
        <template v-if="another">
          <label class="stack"
            >Sheet in {{ another.file.name
            }}<select class="select" v-model="sheetName">
              <option v-for="s of another.book.sheets.filter((s) => !s.hidden)" :key="s.name">{{ s.name }}</option>
            </select></label
          >
          <button type="button" class="btn" :disabled="busy" @click="repeat()">Use steps and compare</button>
          <button type="button" class="btn quiet" @click="dismiss">Cancel</button>
        </template>
        <button v-else type="button" class="btn" :disabled="busy" @click="repeat()">Use on another file</button>
      </div>
      <button type="button" class="btn" :disabled="busy || editing != null" @click="prepare(true)">Load steps</button>
    </div>
  </SidePanel>
</template>
<style scoped>
label.stack {
  gap: 4px;
}
.preview {
  padding: 12px;
  border: 1px solid var(--warn);
  border-radius: var(--r);
  background: var(--warn-tint);
  color: var(--warn);
}
.example {
  max-height: 90px;
  white-space: pre-wrap;
  overflow: auto;
}
.history {
  border-top: 1px solid var(--line);
  padding-top: 12px;
}
ol {
  padding: 0;
}
li {
  font-size: 13px;
  gap: 8px;
  border-bottom: 1px solid var(--line);
  padding: 4px 0;
}
li .btn {
  min-height: 26px;
  padding: 0 8px;
  font-size: 13px;
}
[role='alert'] {
  color: var(--danger);
}
</style>
