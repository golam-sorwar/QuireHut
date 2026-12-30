<script setup lang="ts">
import { computed, onBeforeUnmount, ref, useId, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { call } from '@/lib/bridge';
import { reason } from './read';
import { isSpreadsheet, spreadsheets } from './open';
import { sequence, remember, type Step } from './sequence';
const props = defineProps<{
  file: OpenedFile;
  headings: string[];
  locked: boolean;
  ask: <T>(name: string, params?: Record<string, unknown>, grant?: string, others?: string[]) => Promise<T | undefined>;
}>();
const ops = {
  group: 'Group similar spelling',
  long: 'Turn columns into rows',
  wide: 'Turn rows into columns',
  join: 'Add columns from a table',
  append: 'Join files in a folder',
};
const key = ref(props.headings[0] ?? ''),
  op = ref<keyof typeof ops>('group');
const steps = ref<Step[]>([]),
  busy = ref(false),
  message = ref(''),
  error = ref('');
type Origin = { file: number | null; row: number };
type Pair = { first: Origin; again: Origin };
type Dispute = {
  id: number;
  key: string;
  columns: string[];
  count: number;
  total: number;
  records: { id: number; origin: Origin; values: string[] }[];
};
type Preview = {
  headings: string[];
  count: number;
  sample: string[][];
  stamp: string;
  inputs: number[];
  labels: string[];
  review?: {
    rows: number;
    exact: number;
    changed: number;
    disputed: number;
    groups: Dispute[];
    pages: number;
    distinct: number;
    blank: number;
    matches: (Pair & { values: string[] })[];
    conflicts: (Pair & { key: string; column: string; before: string; after: string })[];
  };
};
const preview = ref<Preview>();
const review = computed(() => preview.value?.review);
const repeatKey = ref(key.value),
  sourceColumn = ref(false),
  removeExact = ref(false),
  confirmed = ref(false);
const radioGroup = useId();
const page = ref(0);
const choices = ref(new Map<number, { keep: number | 'all'; omitted: number }>());
const ready = computed(() => !review.value?.changed || confirmed.value || choices.value.size === review.value.disputed);
const omitted = computed(() => [...choices.value.values()].reduce((sum, choice) => sum + choice.omitted, 0));
function decide(group: Dispute, keep: number | 'all') {
  choices.value.set(group.id, { keep, omitted: keep === 'all' ? 0 : group.count - 1 });
}
function resetReview() {
  preview.value = undefined;
  confirmed.value = false;
  choices.value.clear();
  page.value = 0;
}
const combining = computed(() => steps.value.some((s) => s.op === 'append' || s.op === 'join'));
// A fresh picker grants a new handle. The broker's revision includes the physical file identity.
const selection = computed(() => {
  const inputs = [props.file];
  const handles = new Set([props.file.handle]);
  const revisions = new Set([props.file.revision]);
  const skipped = new Map<OpenedFile, string>();
  const actions = steps.value.map(({ op, key, files }) => {
    const sources: number[] = [];
    for (const f of files) {
      if (!f.handle || f.error) skipped.set(f, 'Unreadable');
      else if (handles.has(f.handle) || (f.revision && revisions.has(f.revision))) skipped.set(f, 'Already included');
      else if (f.include) {
        handles.add(f.handle);
        revisions.add(f.revision);
        sources.push(inputs.length - 1);
        inputs.push(f);
      }
    }
    return { op, key, sources };
  });
  const empty = actions.some((s) => (s.op === 'append' || s.op === 'join') && !s.sources.length);
  const issue = empty
    ? 'Choose another spreadsheet for each step or remove the empty step.'
    : inputs.length > 65
      ? 'Choose up to 64 additional files.'
      : '';
  return { inputs, skipped, actions, issue };
});
function place({ file, row }: Origin) {
  if (file === null) return 'Multiple files';
  return `${preview.value?.labels[file]} · ${row ? 'row ' + row : 'several rows'}`;
}
let generation = 0;
let closed = false;
const held = new Set<string>();
function releaseUnused() {
  const keep = new Set(steps.value.flatMap((s) => s.files.map((f) => f.handle)));
  const handles = [...held].filter((h) => closed || !keep.has(h));
  for (const h of handles) held.delete(h);
  if (handles.length) void call('forget', { handles }).catch(() => undefined);
}
onBeforeUnmount(() => {
  closed = true;
  releaseUnused();
});
watch(
  [steps, repeatKey, sourceColumn, removeExact, () => props.file.handle, () => props.file.revision, () => props.headings],
  () => {
    generation++;
    resetReview();
    error.value = message.value = '';
  },
  { deep: true },
);
function move(i: number, to: number) {
  const item = steps.value.splice(i, 1)[0];
  if (item && to >= 0) steps.value.splice(to, 0, item);
  if (to < 0) releaseUnused();
}
async function choose(mode: 'add' | 'reuse' | 'refresh', index = -1) {
  if (busy.value || props.locked) return;
  busy.value = true;
  error.value = message.value = '';
  const items: Step[] =
    mode === 'reuse'
      ? sequence.value.map((s) => ({ ...s, files: [] }))
      : [{ ...(steps.value[index] ?? { op: op.value, key: key.value }), files: [] }];
  const start = generation;
  try {
    for (const step of items) {
      if (step.op !== 'append' && step.op !== 'join') continue;
      const files =
        step.op === 'append'
          ? await call('pickInputFolder', { recursive: false, only: spreadsheets })
          : await call('pickFiles', { many: false, kinds: ['document'], only: spreadsheets });
      for (const f of files) if (f.handle && f.handle !== props.file.handle) held.add(f.handle);
      if (!files.length || closed || start !== generation) return;
      if (files.length > 1000) throw Error('Choose a smaller folder with up to 1,000 spreadsheets.');
      const previous = new Set(steps.value[index]?.files.filter((f) => f.include).map((f) => f.revision));
      step.files = files
        .filter((f) => isSpreadsheet(f.name))
        .map((f) => ({
          ...f,
          include: mode !== 'refresh' || (!!f.revision && previous.has(f.revision)),
        }));
    }
    if (mode === 'reuse') steps.value = items;
    else if (mode === 'refresh') steps.value.splice(index, 1, ...items);
    else steps.value.push(...items);
  } catch (e) {
    error.value = reason(e);
  } finally {
    releaseUnused();
    busy.value = false;
  }
}
async function apply(save: boolean, conflictPage?: number) {
  const { actions, inputs, issue } = selection.value;
  if (!steps.value.length || busy.value || props.locked || issue) return;
  if (save && (!preview.value || !ready.value)) return;
  const start = generation;
  busy.value = true;
  error.value = message.value = '';
  try {
    const handles = inputs.slice(1).map((f) => f.handle);
    const dest = save ? await call('pickSave', { name: props.file.name.replace(/\.[^.]+$/, '') + '-clean.csv' }) : null;
    if ((save && !dest) || closed || generation !== start) return;
    const options = combining.value
      ? { repeatKey: repeatKey.value, sourceColumn: sourceColumn.value, removeExact: removeExact.value }
      : {};
    const reviewed = save || conflictPage !== undefined ? preview.value?.stamp : undefined;
    const resolutions =
      save && review.value?.changed
        ? confirmed.value
          ? 'all'
          : Object.fromEntries([...choices.value].map(([id, choice]) => [id, choice.keep]))
        : undefined;
    const params = { steps: actions, ...options, reviewed, resolutions, conflictPage };
    if (conflictPage === undefined) resetReview();
    const result = await props.ask<Preview>('shape', params, dest?.grant, handles);
    if (closed || generation !== start) return;
    if (!result || (conflictPage !== undefined && result.stamp !== reviewed)) {
      resetReview();
      error.value = 'The result changed. Preview the steps again.';
      return;
    }
    page.value = conflictPage ?? 0;
    if (save) message.value = 'Saved a clean CSV copy.';
    preview.value = result;
    remember(steps.value);
  } catch (e) {
    if (generation !== start || closed) return;
    resetReview();
    error.value = reason(e);
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <details class="shape">
    <summary>Combine and reshape</summary>
    <fieldset class="stack" :disabled="busy || locked">
      <p>Start with the visible rows. Each step uses the result above it. Folder files must have matching headings.</p>
      <button class="btn" type="button" v-if="sequence.length" @click="choose('reuse')">Reuse last steps</button>
      <div class="stack item" v-for="(s, i) in steps" :key="i">
        <strong>{{ i + 1 }}. {{ ops[s.op] }}</strong>
        <label v-if="s.op !== 'append'">Column<input class="input" v-model="s.key" /></label>
        <div v-if="s.files.length" class="scroll files">
          <template v-for="(f, j) in s.files" :key="j">
            <p v-if="selection.skipped.has(f)">{{ f.name }} · {{ selection.skipped.get(f) }}</p>
            <label v-else-if="s.op === 'append'"
              ><input type="checkbox" v-model="f.include" :aria-label="'Include ' + f.name" /> {{ f.name }}</label
            >
            <p v-else>{{ f.name }}</p>
          </template>
        </div>
        <template v-if="s.op === 'append'">
          <button class="btn" type="button" @click="choose('refresh', i)">Refresh folder</button>
          <p class="hint">Choose the folder again to refresh. New or changed files start unchecked.</p>
        </template>
        <div class="row">
          <button type="button" class="btn" :disabled="!i" @click="move(i, i - 1)">Move up</button
          ><button type="button" class="btn" :disabled="i + 1 === steps.length" @click="move(i, i + 1)">Down</button
          ><button type="button" class="btn" @click="move(i, -1)">Remove</button>
        </div>
      </div>
      <label
        >Next step<select class="input" v-model="op">
          <option v-for="(name, id) in ops" :key="id" :value="id">{{ name }}</option>
        </select></label
      >
      <label v-if="op !== 'append'">Match or keep<input class="input" list="sheet-columns" v-model="key" /></label>
      <datalist id="sheet-columns"><option v-for="h in headings" :key="h" :value="h" /></datalist>
      <p v-if="op === 'group'">Use the first spelling when only spaces, punctuation or capital letters differ.</p>
      <p v-if="op === 'long'">Keep one column and turn the others into Field and Value rows.</p>
      <p v-if="op === 'wide'">Use Field and Value columns to make one row for each matching key.</p>
      <button class="btn" type="button" :disabled="steps.length >= 24" @click="choose('add')">
        {{ op === 'append' ? 'Choose input folder' : op === 'join' ? 'Choose table' : 'Add step' }}
      </button>
      <template v-if="combining">
        <p>
          Starting file: {{ file.name }}. Other files use their first sheet. The source column names the file each row came from,
          not a lookup table.
        </p>
        <label
          >Check repeated values in<input class="input" list="sheet-columns" v-model="repeatKey" placeholder="Exact rows only"
        /></label>
        <label
          ><input type="checkbox" aria-label="Remove exact repeats" v-model="removeExact" /> Remove exact repeats after all steps.
          Keep the first unless you choose another row.</label
        >
        <label
          ><input type="checkbox" aria-label="Add source file column" v-model="sourceColumn" /> Add source file column to the
          copy</label
        >
        <p v-if="selection.issue" role="status">{{ selection.issue }}</p>
      </template>
      <button class="btn" type="button" :disabled="!steps.length || !!selection.issue" @click="apply(false)">
        Preview steps
      </button>
      <template v-if="preview">
        <template v-if="review">
          <strong>Input rows</strong>
          <p v-for="(name, i) in preview.labels" :key="i">
            {{ name }} · {{ preview.inputs[i]?.toLocaleString() }} {{ preview.inputs[i] === 1 ? 'row' : 'rows' }}
          </p>
          <p>
            {{ review.rows.toLocaleString() }} rows after all steps · {{ review.exact.toLocaleString() }} exact repeats
            {{ removeExact ? 'removed' : review.changed ? 'before choices' : 'kept' }}
          </p>
          <p v-if="repeatKey">
            {{ review.distinct.toLocaleString() }} distinct {{ repeatKey }} values · {{ review.blank.toLocaleString() }} blank
            rows in this column
          </p>
          <details v-if="review.exact">
            <summary>Exact repeats · First {{ review.matches.length }}</summary>
            <p v-for="(m, i) in review.matches" :key="i">
              {{ place(m.first) }} and {{ place(m.again) }}: {{ m.values.join(' · ') }}
            </p>
          </details>
          <template v-if="review.groups.length">
            <strong>Choose which rows to keep</strong>
            <p>Pick one whole row for each {{ repeatKey }}. The other rows for that value will be left out, including repeats.</p>
            <details>
              <summary>First differences · First {{ review.conflicts.length }} of {{ review.changed.toLocaleString() }}</summary>
              <p v-for="(m, i) in review.conflicts" :key="i">
                {{ m.key }} · {{ place(m.first) }} and {{ place(m.again) }}<br />{{ m.column }}: {{ m.before || '(empty)' }} →
                {{ m.after || '(empty)' }}
              </p>
            </details>
            <p class="hint">Up to 8 differing columns shown. Long values are shortened.</p>
            <fieldset class="stack item" v-for="group in review.groups" :key="group.id" :disabled="confirmed">
              <legend>{{ repeatKey }}: {{ group.key }}</legend>
              <p v-if="group.records.length < group.total">
                Some of the {{ group.total.toLocaleString() }} records are on another page.
                <template
                  v-if="
                    choices.has(group.id) &&
                    choices.get(group.id)?.keep !== 'all' &&
                    !group.records.some((record) => choices.get(group.id)?.keep === record.id)
                  "
                  >You chose a row on another page.</template
                >
              </p>
              <label v-for="record in group.records" :key="record.id">
                <input
                  type="radio"
                  :name="radioGroup + '-' + group.id"
                  :checked="choices.get(group.id)?.keep === record.id"
                  @change="decide(group, record.id)"
                />
                {{ place(record.origin) }}
                <span v-for="(value, i) in record.values" :key="i"> · {{ group.columns[i] }}: {{ value || '(empty)' }}</span>
              </label>
              <label v-if="review.disputed > 1">
                <input
                  type="radio"
                  :name="radioGroup + '-' + group.id"
                  :checked="choices.get(group.id)?.keep === 'all'"
                  @change="decide(group, 'all')"
                />
                Keep different rows for {{ group.key }}
              </label>
            </fieldset>
            <div v-if="review.pages > 1" class="row">
              <button class="btn" type="button" :disabled="!page" @click="apply(false, page - 1)">Previous records</button>
              {{ page + 1 }} / {{ review.pages }}
              <button class="btn" type="button" :disabled="page + 1 >= review.pages" @click="apply(false, page + 1)">
                Next records
              </button>
            </div>
            <label v-if="!choices.size || review.disputed === 1">
              <input type="checkbox" aria-label="Keep different rows" v-model="confirmed" @change="choices.clear()" />
              Keep different rows for every {{ repeatKey }}
            </label>
            <button v-else class="btn" type="button" @click="choices.clear()">Clear choices</button>
            <p role="status" v-if="!confirmed">Decided: {{ choices.size }} of {{ review.disputed }}</p>
          </template>
        </template>
        <p role="status">
          {{ (preview.count - omitted).toLocaleString() }} result rows
          <template v-if="!omitted"> · First {{ preview.sample.length }} shown, up to 8 columns</template>
        </p>
        <div class="scroll" v-if="!omitted">
          <table>
            <thead>
              <tr>
                <th v-for="(h, j) in preview.headings" :key="j">{{ h }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="(row, i) in preview.sample" :key="i">
                <td v-for="(v, j) in row" :key="j">{{ v }}</td>
              </tr>
            </tbody>
          </table>
        </div>
        <button
          v-if="!review?.changed || review.groups.length"
          class="btn primary"
          type="button"
          :disabled="!ready"
          @click="apply(true)"
        >
          Save clean copy
        </button></template
      >
    </fieldset>
    <p role="status" v-if="busy || message">{{ busy ? 'Working…' : message }}</p>
    <p v-if="error" role="alert">{{ error }}</p>
  </details>
</template>
<style scoped>
.shape {
  font-size: 13px;
  border-top: 1px solid var(--line);
  padding-block: 12px;
  overflow-wrap: anywhere;
}
.files {
  max-height: 12rem;
}
.files label {
  padding-block: var(--gap-1);
}
.row {
  flex-wrap: wrap;
}
summary {
  font-weight: 600;
  cursor: pointer;
}
fieldset {
  min-width: 0;
  padding: 12px 0;
  border: none;
}
.item {
  border-left: 3px solid var(--action);
  padding-left: 8px;
}
label,
.input {
  width: 100%;
  display: block;
}
td,
th {
  white-space: nowrap;
  padding: 4px 8px;
  border: 1px solid var(--line);
}
</style>
