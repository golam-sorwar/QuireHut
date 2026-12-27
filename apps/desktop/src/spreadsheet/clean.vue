<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, reactive, ref, shallowRef, watch } from 'vue';
import type { DataTable } from '@/bindings/DataTable';
import SidePanel from '@/components/work/SidePanel.vue';
import { AppError, call } from '@/lib/bridge';
import { invokeDataCommand, phoneCountryCode, type TransformStep } from '@/lib/data';
import { readFailure } from './read';
import { headings, origins, sheetTable } from './save';
import { actions, actionSteps, changes, history, label, type Draft } from './clean';
import type { SheetView } from './view';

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
type Preview = ReturnType<typeof changes> & { before: DataTable; after: DataTable; steps: TransformStep[] };
const preview = shallowRef<Preview>();
let initial = props.view.table;
const applyButton = ref<HTMLButtonElement>(),
  reviewButton = ref<HTMLButtonElement>();
let base: DataTable | undefined;
let revision = 0;
function dismiss() {
  revision++;
  if (preview.value && props.view.mark === preview.value.mark) props.view.mark = null;
  preview.value = undefined;
  error.value = '';
  status.value = '';
}
watch(
  () => props.view,
  (view, prior) => {
    if (prior && preview.value && prior.mark === preview.value.mark) prior.mark = null;
    dismiss();
    const stored = history(view).get(view.sheet.name);
    initial = view.table;
    base = stored?.original;
    steps.value = stored?.steps ?? [];
    if (stored) view.table = stored.table;
  },
  { immediate: true, flush: 'sync' },
);
function remember() {
  const view = props.view;
  if (base && view.table && steps.value.length)
    history(view).set(view.sheet.name, { original: base, table: view.table, steps: steps.value });
  else history(view).delete(view.sheet.name);
}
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
      const [file] = await call('pickFiles', { many: false, kinds: ['file'] });
      if (!file || !current()) return;
      const profile = await invokeDataCommand<{ steps?: TransformStep[] }>('dataLoadProfile', { handle: file.handle });
      if (!current()) return;
      if (!profile?.steps?.length) throw Error('Choose a file made with Save steps.');
      recipe = profile.steps;
    } else recipe = actionSteps(draft);
    if (steps.value.length + recipe.length > 64) throw Error('A set of steps can have up to 64 actions. Save the copy first.');
    if (recipe.some((s) => s.op === 'join' || s.op === 'append'))
      throw Error('These steps use two tables. Load them in Compare.');
    const view = props.view;
    const before = sheetTable(view);
    const after = await transform(before, recipe);
    if (!current()) return;
    const diff = changes(before, after, recipe, view.columns);
    if (!diff.count) {
      status.value = 'No rows would change.';
      return;
    }
    preview.value = { ...diff, before, after, steps: recipe };
    view.mark = diff.mark;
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
  steps.value = [...steps.value, ...review.steps];
  props.view.table = review.after;
  remember();
  void nextTick(() => reviewButton.value?.focus());
  status.value = review.count.toLocaleString() + (review.count === 1 ? ' row changed.' : ' rows changed.');
}
function undo() {
  if (!steps.value.length || !base) return;
  const original = base;
  return run(async (current) => {
    const remaining = steps.value.slice(0, -1);
    // Replay the short recipe rather than retaining a workbook for every undo.
    const table = remaining.length ? await transform(original, remaining) : initial;
    if (!current()) return;
    props.view.table = table;
    steps.value = remaining;
    if (!remaining.length) base = undefined;
    remember();
    status.value = 'Undid the last step.';
  });
}
function save() {
  return run(async (current) => {
    const dest = await call('pickSave', { name: props.view.book.name.replace(/\.(xlsx|[ct]sv)$/i, '') + '-steps.json' });
    if (!dest || !current()) return;
    await invokeDataCommand('dataSaveProfile', {
      origins: origins(props.view),
      grant: dest.grant,
      profile: { version: 1, steps: steps.value },
    });
    if (current()) status.value = 'Steps saved.';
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
      <form class="stack" @submit.prevent="prepare()">
        <label class="stack"
          >Action
          <select class="select" aria-label="Action" v-model="draft.op" :disabled="busy">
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
          Apply {{ preview.count.toLocaleString() }} {{ preview.count === 1 ? 'change' : 'changes' }}
        </button>
        <button class="btn quiet" type="button" @click="dismiss">Cancel preview</button>
      </div>
      <p v-if="status" role="status">{{ status }}</p>
      <p v-if="error" role="alert">{{ error }}</p>
      <div v-if="steps.length" class="stack history">
        <ol>
          <li v-for="(step, i) in steps" :key="i">{{ label(step) }}</li>
        </ol>
        <div class="row wrap">
          <button class="btn" type="button" :disabled="busy" @click="undo">Undo</button>
          <button class="btn" type="button" :disabled="busy" @click="save">Save steps</button>
        </div>
      </div>
      <button type="button" class="btn" :disabled="busy" @click="prepare(true)">Load steps</button>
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
  padding-left: 22px;
}
[role='alert'] {
  color: var(--danger);
}
</style>
