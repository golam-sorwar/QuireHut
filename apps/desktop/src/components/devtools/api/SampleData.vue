<script setup lang="ts">
import SendTo from '@/components/work/SendTo.vue';
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { ApiProject } from '@/bindings/ApiProject';
import type { SampleDefinition } from '@/bindings/SampleDefinition';
import type { SampleTable } from '@/bindings/SampleTable';
import type { SampleField } from '@/bindings/SampleField';
import type { SampleKind } from '@/bindings/SampleKind';
import AppIcon from '@/components/AppIcon.vue';
import EmptyScreen from '@/components/work/EmptyScreen.vue';
import AreaList from './AreaList.vue';
import { asError, call } from '@/lib/bridge';
import { explain } from '@/lib/format';
import { mock } from './mock';
import { chooseServer } from '@/lib/sendTo/route';
import { asTable } from './response';
import { readJson } from '@/lib/exact_json';

const props = defineProps<{ project: ApiProject }>();
const definition = computed(() => props.project.samples);
const tables = computed(() => definition.value.tables);
const selected = ref(0);
const table = computed(() => tables.value[selected.value]);
const query = ref('');
const found = computed(() => {
  const words = query.value.trim().toLowerCase();
  return tables.value
    .map((item, index) => ({ item, index }))
    .filter(({ item }) => [item.name, ...item.fields.map((f) => f.name)].join(' ').toLowerCase().includes(words));
});
const formats = { json: 'JSON', jsonl: 'JSON Lines', csv: 'CSV', xlsx: 'Excel', sql: 'SQL' };
const format = ref<keyof typeof formats>('json');
const single = computed(() => !['json', 'sql'].includes(format.value));
const kinds: Record<SampleKind, string> = {
  sequence: 'Number in order',
  uuid: 'UUID',
  code: 'Code with zeros',
  firstName: 'First name',
  lastName: 'Last name',
  company: 'Company',
  email: 'Email',
  phone: 'Phone',
  address: 'Address',
  text: 'Short text',
  integer: 'Integer',
  decimal: 'Decimal',
  price: 'Price',
  date: 'Date',
  after: 'Date after a field',
  boolean: 'Yes or no',
  choice: 'Weighted choice',
  link: 'Linked field',
};
type Preview = { tables: { name: string; rows: Record<string, unknown>[] }[] };
const preview = shallowRef<{ name: string; rows: Record<string, unknown>[]; count: number }[]>();
const result = computed(() => preview.value?.find((t) => t.name === table.value?.name));
const job = ref('');
const loading = ref(false),
  notice = ref(''),
  warning = ref('');
const busy = computed(() => !!job.value || loading.value);
const reading = ref(false);
const links = computed(() =>
  tables.value.flatMap((t) =>
    t === table.value
      ? []
      : t.fields
          .filter((f) => !f.empty && (f.unique || f.kind === 'sequence' || f.kind === 'uuid'))
          .map((f) => t.name + '.' + f.name),
  ),
);
watch(
  definition,
  () => {
    preview.value = undefined;
    notice.value = '';
    warning.value = '';
  },
  { deep: true },
);
function field(name: string, kind: SampleKind = 'text'): SampleField {
  return { kind, name, empty: 0, unique: kind === 'sequence', min: null, max: null, reference: null, choices: [] };
}
function linked() {
  const customers: SampleTable = {
    name: 'customers',
    rows: 50,
    fields: [field('id', 'sequence'), field('name', 'firstName'), field('email', 'email')],
  };
  const orders: SampleTable = {
    name: 'orders',
    rows: 80,
    fields: [field('id', 'sequence'), { ...field('customer_id', 'link'), reference: 'customers.id' }, field('amount', 'price')],
  };
  tables.value.push(customers, orders);
}
/** Adds tables together. A table that gets another name here keeps the links that lead to it. */
function addLinked(items: SampleTable[]) {
  const taken = new Set(tables.value.map((t) => t.name)),
    names = new Map<string, string>();
  for (const { name } of items) {
    let next = name;
    for (let n = 2; taken.has(next); n++) next = name + n;
    taken.add(next);
    names.set(name, next);
  }
  for (const item of items) {
    for (const f of item.fields) {
      const at = f.kind === 'link' ? (f.reference?.indexOf('.') ?? -1) : -1;
      if (at > 0) f.reference = (names.get(f.reference!.slice(0, at)) ?? '') + f.reference!.slice(at);
    }
    item.name = names.get(item.name)!;
  }
  selected.value = tables.value.length;
  tables.value.push(...items);
  query.value = '';
}
function addTable(
  item: SampleTable = { name: 'items', rows: 10, fields: [field('id', 'sequence'), field('name', 'firstName')] },
) {
  const base = item.name;
  for (let n = 2; tables.value.some((t) => t.name === item.name); n++) item.name = base + n;
  tables.value.push(item);
  selected.value = tables.value.length - 1;
  query.value = '';
}
function remove() {
  tables.value.splice(selected.value, 1);
  selected.value = Math.max(0, selected.value - 1);
}
function renameTable(name: string) {
  const t = table.value;
  if (!t) return;
  for (const target of tables.value) {
    for (const f of target.fields) {
      if (f.kind === 'link' && f.reference?.startsWith(t.name + '.')) f.reference = name + f.reference.slice(t.name.length);
    }
  }
  for (const route of props.project.routes) if (route.table === t.name) route.table = name;
  t.name = name;
}
function renameField(f: SampleField, name: string) {
  const t = table.value;
  if (!t) return;
  for (const target of tables.value) {
    for (const entry of target.fields) {
      if (entry.kind === 'link' && entry.reference === t.name + '.' + f.name) entry.reference = t.name + '.' + name;
      if (target === t && entry.kind === 'after' && entry.reference === f.name) entry.reference = name;
    }
  }
  f.name = name;
}
function dates(index: number) {
  return table.value?.fields.slice(0, index).filter((f) => f.kind === 'date' && !f.empty) ?? [];
}
function type(f: SampleField, index: number, kind: SampleKind) {
  f.kind = kind;
  f.min = null;
  f.max = null;
  f.reference = kind === 'link' ? (links.value[0] ?? null) : kind === 'after' ? (dates(index)[0]?.name ?? null) : null;
  f.choices = kind === 'choice' ? [{ value: '', weight: 1 }] : [];
}
function boundValue(f: SampleField, amount: number | null) {
  if (f.kind !== 'date' || amount === null) return amount;
  const date = new Date(amount * 86400000);
  return Number.isFinite(date.getTime()) ? date.toISOString().slice(0, 10) : '';
}
function bound(f: SampleField, key: 'min' | 'max', event: Event) {
  const amount = (event.target as HTMLInputElement).valueAsNumber;
  f[key] = !Number.isFinite(amount) ? null : f.kind === 'date' ? amount / 86400000 : amount;
}
const csvHeadings = ref(false);
const several = (n: number, one: string) => `${n} ${one}${n === 1 ? '' : 's'}`;
async function describe() {
  if (busy.value) return;
  loading.value = true;
  notice.value = '';
  warning.value = '';
  try {
    const [picked] = await call('pickFiles', { many: false, kinds: ['file'], any: true });
    if (!picked) return;
    reading.value = true;
    const {
      definition: found,
      links: joins,
      leftOut,
    } = (await call('runTool', {
      kind: 'api.shape',
      handles: [picked.handle],
      params: { description: true },
    })) as { definition: SampleDefinition; links: number; leftOut: number };
    if (tables.value.length + found.tables.length > 64) {
      warning.value = 'A project can have 64 sample tables. Remove some first.';
      return;
    }
    addLinked(found.tables);
    // The change of the tables clears the old notice first.
    await nextTick();
    notice.value =
      `Added ${several(found.tables.length, 'table')} with ${several(joins, 'link')}. Press Generate rows to fill them.` +
      (leftOut ? ` ${several(leftOut, 'part')} left out: lists, nested, private or circular fields.` : '');
  } catch (e) {
    warning.value = explain(asError(e)).title;
  } finally {
    loading.value = reading.value = false;
  }
}
async function shape() {
  if (busy.value) return;
  loading.value = true;
  notice.value = '';
  warning.value = '';
  try {
    const [picked] = await call('pickFiles', { many: false, kinds: ['file'], any: true });
    if (!picked) return;
    reading.value = true;
    const headings = csvHeadings.value;
    csvHeadings.value = false;
    const sample = (await call('runTool', {
      kind: 'api.shape',
      handles: [picked.handle],
      params: { csvHeadings: headings },
    })) as SampleDefinition;
    for (const t of sample.tables) addTable(t);
  } catch (e) {
    warning.value = explain(asError(e)).title;
  } finally {
    loading.value = reading.value = false;
  }
}
async function generate(exporting = false) {
  if (busy.value || !table.value) return;
  notice.value = '';
  warning.value = '';
  const id = crypto.randomUUID();
  loading.value = true;
  try {
    const grant = exporting ? await call('pickSave', { name: (single.value ? 'records' : 'tables') + '.' + format.value }) : null;
    if (exporting && !grant) return;
    job.value = id;
    const reply = await call('runTool', {
      kind: 'api.sample',
      handles: [],
      params: {
        definition: definition.value,
        format: exporting ? format.value : 'json',
        table: exporting && single.value ? table.value.name : null,
        job: id,
      },
      ...(grant ? { saveGrant: grant.grant } : {}),
    });
    if (job.value !== id) return;
    if (exporting)
      notice.value = 'Saved ' + formats[format.value] + ' · ' + (reply as { bytes: number }).bytes.toLocaleString() + ' bytes.';
    else {
      // Export regenerates the same rows from this definition. Retain just the visible sample.
      preview.value = (reply as Preview).tables.map(({ name, rows }) => ({ name, count: rows.length, rows: rows.slice(0, 40) }));
    }
  } catch (e) {
    if (asError(e).code === 'cancelled') notice.value = 'Cancelled.';
    else if (job.value === id || !notice.value) warning.value = explain(asError(e)).title;
  } finally {
    if (job.value === id) job.value = '';
    loading.value = false;
  }
}
async function sheet() {
  const item = table.value;
  if (!item || !result.value || item.rows * item.fields.length > 1000000) throw new RangeError();
  const source = definition.value;
  const reply = (await call('runTool', {
    kind: 'api.sample',
    handles: [],
    params: { definition: source, format: 'json', job: crypto.randomUUID() },
  })) as Preview;
  const rows = reply.tables.find((t) => t.name === item.name)?.rows;
  if (!result.value || item !== table.value || !rows || rows.length !== item.rows) throw Error();
  const data = asTable(readJson(JSON.stringify(rows)));
  if (!data) throw Error();
  return { ...data, sourceName: 'Sample data', sheetName: item.name };
}
function toServer() {
  if (!table.value || mock.port || mock.busy) throw Error();
  const tableName = table.value.name;
  const path = '/' + encodeURIComponent(tableName);
  const routes = props.project.routes;
  let made = false;
  if (!routes.some((r) => r.path === path && r.method === 'GET' && r.table === tableName)) {
    if (routes.length >= 200 || routes.some((r) => r.path === path && r.method === 'GET')) throw Error();
    routes.push({ method: 'GET', path, table: tableName, status: 200, delay: 0, body: '', headers: [] });
    made = true;
  }
  chooseServer.value = true;
  return () => {
    if (!made) return 'This route was there before. Remove it in Mock server if you no longer need it.';
    if (mock.port || mock.busy) return 'Stop the server first.';
    const at = routes.findIndex((r) => r.path === path && r.method === 'GET' && r.table === tableName);
    if (at >= 0) routes.splice(at, 1);
    return undefined;
  };
}
async function cancel() {
  const id = job.value;
  if (!id) return;
  try {
    const stopped = await call('runTool', { kind: 'api.cancel', handles: [], params: { job: id } });
    if (stopped && job.value === id) {
      job.value = '';
      notice.value = 'Cancelled.';
    }
  } catch {
    warning.value = 'Could not cancel. Wait for this job to finish.';
  }
}
onBeforeUnmount(() => void cancel());
</script>
<template>
  <div class="samples">
    <AreaList
      v-model:query="query"
      title="Tables"
      label="Sample tables"
      search="Search tables"
      add="Add table"
      :full="busy"
      empty="No tables yet"
      detail="A table holds made-up records for tests."
      :loading="reading && !tables.length ? 'Reading the file…' : undefined"
      :total="tables.length"
      :found="found.length"
      :chosen="selected"
      @add="addTable()"
    >
      <button
        v-for="{ item, index } in found"
        :key="index"
        type="button"
        class="branch"
        :title="item.name"
        :aria-pressed="selected === index"
        :disabled="busy"
        @click="selected = index"
      >
        <AppIcon name="table" :size="16" /><span class="clip">{{ item.name || 'Untitled' }}</span
        ><span class="count">{{ Number(item.rows).toLocaleString() }} {{ item.rows === 1 ? 'row' : 'rows' }}</span>
      </button>
    </AreaList>
    <div class="details scroll">
      <div class="line">
        <button type="button" class="btn" title="Take the fields from a JSON or CSV file" :disabled="busy" @click="shape">
          Use file structure
        </button>
        <button
          type="button"
          class="btn"
          title="Make linked tables from the schemas of an OpenAPI 3 file"
          :disabled="busy"
          @click="describe"
        >
          Use API description
        </button>
        <label class="inline">
          <input type="checkbox" v-model="csvHeadings" aria-label="Use first row as CSV headings" :disabled="busy" />
          Use first row as CSV headings
        </label>
        <label class="inline" title="The same number gives the same rows again"
          >Start number<input
            type="number"
            aria-label="Start number"
            min="0"
            max="4294967295"
            class="input num"
            v-model.number="definition.seed"
            :disabled="busy"
        /></label>
      </div>
      <EmptyScreen
        v-if="!table"
        sentence="Try 50 customers and 80 orders"
        detail="Each order belongs to a customer. The same start number gives the same rows again."
        :primary="{ label: 'Create linked tables', run: linked, disabled: busy }"
      />
      <template v-else>
        <fieldset class="panel" :disabled="busy">
          <div class="line">
            <label class="inline grow"
              >Name
              <input
                class="input"
                aria-label="Table name"
                :value="table.name"
                @input="renameTable(($event.target as HTMLInputElement).value)"
            /></label>
            <label class="inline"
              >Rows <input class="input num" type="number" min="1" max="100000" aria-label="Rows" v-model.number="table.rows"
            /></label>
            <button class="btn quiet" type="button" aria-label="Remove table" title="Remove table" @click="remove">
              <AppIcon name="trash" :size="16" />
            </button>
          </div>
          <div v-for="(f, i) in table.fields" :key="i" class="sample-field">
            <div class="line">
              <input
                class="input grow"
                :aria-label="'Field ' + (i + 1) + ' name'"
                :value="f.name"
                placeholder="Field name"
                @input="renameField(f, ($event.target as HTMLInputElement).value)"
              />
              <select
                class="select grow"
                :aria-label="'Field ' + (i + 1) + ' type'"
                :value="f.kind"
                @change="type(f, i, ($event.target as HTMLSelectElement).value as SampleKind)"
              >
                <option v-for="(label, kind) in kinds" :key="kind" :value="kind">{{ label }}</option>
              </select>
              <label class="inline"
                >Empty %
                <input
                  class="input percent"
                  type="number"
                  min="0"
                  max="100"
                  v-model.number="f.empty"
                  :aria-label="'Field ' + (i + 1) + ' percent empty'"
              /></label>
              <label class="inline"
                ><input type="checkbox" v-model="f.unique" :aria-label="'Field ' + (i + 1) + ' unique'" /> Unique</label
              >
              <button class="btn quiet" type="button" :aria-label="'Remove field ' + (i + 1)" @click="table.fields.splice(i, 1)">
                <AppIcon name="trash" :size="16" />
              </button>
            </div>
            <div v-if="f.kind === 'link' || f.kind === 'after'" class="line">
              <select class="select grow" :aria-label="'Field ' + (i + 1) + ' reference'" v-model="f.reference">
                <option :value="null">Choose a field</option>
                <option v-for="target in f.kind === 'link' ? links : dates(i).map((d) => d.name)" :key="target">
                  {{ target }}
                </option>
              </select>
              <span class="hint">{{
                f.kind === 'link'
                  ? 'Choose a populated, unique field in another table.'
                  : 'Choose an earlier date field. Set a range in days.'
              }}</span>
            </div>
            <div v-if="['sequence', 'integer', 'decimal', 'price', 'code', 'date', 'after'].includes(f.kind)" class="line">
              <label class="inline" v-for="key in ['min', 'max'] as const" :key="key">
                {{ key === 'min' ? 'Minimum' : 'Maximum' }}
                <input
                  class="input bound"
                  :type="f.kind === 'date' ? 'date' : 'number'"
                  :step="['decimal', 'price'].includes(f.kind) ? 0.01 : 1"
                  placeholder="Auto"
                  :aria-label="'Field ' + (i + 1) + (key === 'min' ? ' minimum' : ' maximum')"
                  :value="boundValue(f, f[key])"
                  @input="bound(f, key, $event)"
                />
              </label>
            </div>
            <template v-if="f.kind === 'choice'">
              <div v-for="(choice, n) in f.choices" :key="n" class="line">
                <input
                  v-model="choice.value"
                  class="input grow"
                  :aria-label="'Choice ' + (n + 1) + ' value'"
                  placeholder="Choice"
                />
                <label class="inline"
                  >Weight<input
                    class="input num"
                    v-model.number="choice.weight"
                    type="number"
                    min="1"
                    :aria-label="'Choice ' + (n + 1) + ' weight'"
                /></label>
                <button type="button" class="btn quiet" @click="f.choices.splice(n, 1)">Remove</button>
              </div>
              <button type="button" class="btn" @click="f.choices.push({ value: '', weight: 1 })">Add choice</button>
            </template>
          </div>
          <button class="btn" type="button" @click="table.fields.push(field(''))">Add field</button>
        </fieldset>
        <div class="line">
          <button v-if="!busy" class="btn primary" type="button" @click="generate()">Generate rows</button>
          <button v-else-if="job" type="button" class="btn" @click="cancel">Cancel</button>
          <select class="select format" v-model="format" aria-label="Export format" :disabled="busy">
            <option v-for="(label, ext) in formats" :key="ext" :value="ext">{{ label }}</option>
          </select>
          <button type="button" class="btn" @click="generate(true)" :disabled="busy">Export data</button>
          <span class="hint">{{ single ? 'Only ' + table.name : 'All tables' }}</span>
        </div>
        <p v-if="mock.port" class="hint">Restart the server to use changed sample data.</p>
      </template>
      <span v-if="busy || notice" role="status" class="hint">{{ busy ? 'Working…' : notice }}</span>
      <p v-if="warning" role="alert" class="warning">{{ warning }}</p>
      <section v-if="table && result" class="panel">
        <SendTo
          :title="table.name"
          :records="table.rows * table.fields.length <= 1000000 ? sheet : undefined"
          :mock-size="{ rows: Number(table.rows), columns: table.fields.length, bytes: 0 }"
          :mock="!mock.port && !mock.busy ? toServer : undefined"
        />
        <strong>{{ table.name }} · {{ result.count.toLocaleString() }} {{ result.count === 1 ? 'row' : 'rows' }}</strong>
        <p v-if="result.count > 40" class="hint">Showing the first 40 rows. Export data for the full table.</p>
        <div class="preview scroll selectable" role="region" aria-label="Generated rows" tabindex="0">
          <table>
            <thead>
              <tr>
                <th v-for="f in table.fields" :key="f.name">{{ f.name }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="(row, i) in result.rows" :key="i">
                <td v-for="f in table.fields" :key="f.name">{{ row[f.name] }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>
    </div>
  </div>
</template>
<style scoped>
.samples {
  display: flex;
  flex: 1;
  min-width: 0;
  min-height: 0;
}
.details {
  flex: 1;
  padding: 16px;
}
.details,
.panel,
.sample-field {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  align-content: start;
  gap: 12px;
  min-width: 0;
}
.panel {
  padding: 12px;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  margin: 0;
}
.line,
.inline {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.line {
  flex-wrap: wrap;
}
.inline {
  font-size: 13px;
}
.num {
  width: 102px;
}
.grow {
  flex: 1 1 152px;
  min-width: 0;
}
.grow input {
  flex: 1;
  min-width: 0;
}
.percent {
  width: 70px;
}
.sample-field {
  padding-top: 8px;
  border-top: 1px solid var(--line);
  gap: 8px;
}
.bound {
  width: 145px;
}
.format {
  width: 140px;
}
.panel > .btn,
.sample-field > .btn {
  justify-self: start;
}
.warning {
  font-size: 13px;
  color: var(--warn);
}
.preview {
  max-height: 300px;
}
table {
  width: 100%;
  border-collapse: collapse;
  font-size: 13px;
}
th,
td {
  text-align: left;
  padding: 8px;
  border-bottom: 1px solid var(--line);
  white-space: nowrap;
}
th {
  position: sticky;
  top: 0;
  background: var(--sunken);
}
</style>
