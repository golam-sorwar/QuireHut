<script setup lang="ts">
import { ref, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { call } from '@/lib/bridge';
import { readFailure } from './read';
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
type Preview = { headings: string[]; count: number; sample: string[][] };
const preview = ref<Preview>();
watch(
  steps,
  () => {
    preview.value = undefined;
    error.value = message.value = '';
  },
  { deep: true },
);
function move(i: number, to: number) {
  const item = steps.value.splice(i, 1)[0];
  if (item && to >= 0) steps.value.splice(to, 0, item);
}
async function pick(step: Step) {
  const files =
    step.op === 'append'
      ? await call('pickInputFolder', { recursive: false })
      : await call('pickFiles', { many: false, kinds: ['document'], only: spreadsheets });
  step.files = files.filter((f) => f.handle !== props.file.handle && isSpreadsheet(f.name) && !f.error && f.handle);
  if (!step.files.length) throw Error('Choose a spreadsheet, or a folder with other spreadsheets.');
}
async function add() {
  const s: Step = { op: op.value, key: key.value, files: [] };
  try {
    if (s.op === 'append' || s.op === 'join') await pick(s);
    steps.value.push(s);
  } catch (e) {
    error.value = e instanceof Error ? e.message : readFailure(e);
  }
}
async function apply(save: boolean) {
  if (!steps.value.length || busy.value) return;
  busy.value = true;
  error.value = message.value = '';
  try {
    const handles: string[] = [];
    const actions = steps.value.map(({ op, key, files }) => ({ op, key, sources: files.map((f) => handles.push(f.handle) - 1) }));
    const dest = save ? await call('pickSave', { name: props.file.name.replace(/\.[^.]+$/, '') + '-clean.csv' }) : null;
    if (save && !dest) return;
    const result = await props.ask<Preview>('shape', { steps: actions }, dest?.grant, handles);
    if (!result) return;
    if (save) message.value = 'Saved a clean CSV copy.';
    preview.value = result;
    remember(steps.value);
  } catch (e) {
    error.value = readFailure(e);
  } finally {
    busy.value = false;
  }
}
async function reuse() {
  const items = sequence.value.map((s) => ({ ...s, files: [] }));
  try {
    for (const s of items) if (s.op === 'join' || s.op === 'append') await pick(s);
    steps.value = items;
  } catch (e) {
    error.value = e instanceof Error ? e.message : readFailure(e);
  }
}
</script>
<template>
  <details class="shape">
    <summary>Combine and reshape</summary>
    <fieldset class="stack" :disabled="busy || locked">
      <p>Start with the visible rows. Each step uses the result above it. Folder files must have matching headings.</p>
      <button class="btn" type="button" v-if="sequence.length" @click="reuse">Reuse last steps</button>
      <div class="stack item" v-for="(s, i) in steps" :key="i">
        <strong>{{ i + 1 }}. {{ ops[s.op] }}</strong>
        <label v-if="s.op !== 'append'">Column<input class="input" v-model="s.key" /></label>
        <p v-if="s.files.length">{{ s.files.length }} files · {{ s.files[0]?.name }}</p>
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
      <label v-if="op !== 'append'"
        >Match or keep<input class="input" list="sheet-columns" v-model="key" /><datalist id="sheet-columns">
          <option v-for="h in headings" :key="h" :value="h" /></datalist
      ></label>
      <p v-if="op === 'group'">Use the first spelling when only spaces, punctuation or capital letters differ.</p>
      <p v-if="op === 'long'">Keep one column and turn the others into Field and Value rows.</p>
      <p v-if="op === 'wide'">Use Field and Value columns to make one row for each matching key.</p>
      <button class="btn" type="button" :disabled="steps.length >= 24" @click="add">
        {{ op === 'append' ? 'Choose input folder' : op === 'join' ? 'Choose table' : 'Add step' }}
      </button>
      <button class="btn" type="button" :disabled="!steps.length" @click="apply(false)">Preview steps</button>
      <template v-if="preview"
        ><p>{{ preview.count.toLocaleString() }} result rows · First {{ preview.sample.length }} shown</p>
        <div class="scroll">
          <table>
            <thead>
              <tr>
                <th v-for="h in preview.headings" :key="h">{{ h }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="(row, i) in preview.sample" :key="i">
                <td v-for="(v, j) in row" :key="j">{{ v }}</td>
              </tr>
            </tbody>
          </table>
        </div>
        <button class="btn primary" type="button" @click="apply(true)">Save clean copy</button></template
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
  padding-left: 6px;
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
