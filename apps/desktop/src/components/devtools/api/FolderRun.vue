<script setup lang="ts">
import RunChart from './RunChart.vue';
import SendTo from '@/components/work/SendTo.vue';
import { computed, inject, nextTick, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { ApiProject } from '@/bindings/ApiProject';
import { asError, call } from '@/lib/bridge';
import { explain } from '@/lib/format';
import { defaultImportOptions, type DataTable } from '@/lib/data';
import { openReviewedTable } from '@/lib/store';
import { releaseReply, reviewRun, runLimit, runRows, type RunResult } from './runner';
import { reportFile, reportTable, summary, type ReportFormat } from './report';
import { answerTable } from './answerTable';
import { cancelApi, sendApi } from './dispatch';
import type { Secrets } from './request';
import type { Reply } from './checks';
import { sessionKey } from './session';

const props = defineProps<{
  project: ApiProject;
  selected: number;
  environment: number;
  environmentId?: string;
  input?: import('@/lib/sendTo/route').RunInput;
  secrets: Secrets;
}>();
const emit = defineEmits<{ open: [index: number, reply: Reply | null]; running: [active: boolean] }>();
const folder = ref((props.project.folders?.[props.selected] ?? []).join('/'));
const folders = computed(() => [
  ...new Set(['', ...(props.project.folders ?? []).flatMap((path) => path.map((_, i) => path.slice(0, i + 1).join('/')))]),
]);
const order = computed(() =>
  data.value === 'sheet'
    ? [props.selected]
    : props.project.requests
        .map((_, i) => i)
        .filter((i) => {
          const path = props.project.folders?.[i]?.join('/') ?? '';
          return !folder.value || path === folder.value || path.startsWith(folder.value + '/');
        }),
);
const environment = computed(() => props.project.environments[props.environment]!);
const data = ref(props.input ? 'sheet' : ''),
  parallel = ref(1),
  repeat = ref(1),
  stopFirst = ref(false);
const busy = ref(false),
  reviewing = ref(false),
  cancelled = ref(false),
  approved = ref(false),
  status = ref(''),
  progress = ref(0);
const answers = shallowRef<DataTable | null>(null);
const rows = shallowRef<RunResult[]>([]);
const page = ref(0),
  pageSize = 100;
const visible = computed(() => rows.value.slice(page.value * pageSize, (page.value + 1) * pageSize));
const description = computed(() => summary(rows.value));
const log = inject(sessionKey, undefined)?.log;
const active = new Set<string>();
const failures = new Map<RunResult, Reply>();
const saving = ref(false);
const locked = computed(() => busy.value || reviewing.value || saving.value);
const preview = ref<HTMLElement>();
type Records = Record<string, string>[];
const review = shallowRef<ReturnType<typeof reviewRun> & { batch: Records }>();
let closed = false;

function discardAnswers() {
  for (const reply of failures.values()) void releaseReply(reply);
  failures.clear();
}

function reset() {
  if (busy.value) return;
  review.value = undefined;
  approved.value = false;
  status.value = '';
  rows.value = [];
  answers.value = null;
  discardAnswers();
  page.value = 0;
}
watch(
  () => props.input,
  (value) => {
    data.value = value ? 'sheet' : '';
    if (value) {
      repeat.value = 1;
      reset();
    }
  },
);
watch([folder, data, parallel, repeat, stopFirst, () => props.environment, () => props.project], reset, { deep: true });

async function load(): Promise<Records | undefined> {
  if (!data.value) return [{}];
  if (data.value === 'csv' || data.value === 'sheet') {
    const input = data.value === 'sheet' ? props.input : undefined;
    if (data.value === 'sheet' && !input) throw Error();
    const file = input?.file ?? (await call('pickFiles', { many: false, kinds: ['file'], any: true }))[0];
    if (!file || closed) return;
    if (file.error || !(input ? /\.(?:csv|tsv|xlsx)$/i : /\.csv$/i).test(file.name)) throw Error();
    const table = (await call('runTool', {
      kind: 'data.import',
      handles: [file.handle],
      params: {
        options: {
          ...defaultImportOptions(),
          headerRow: 0,
          ...input?.reading,
          ...(input && /\.xlsx$/i.test(file.name) ? { sheet: input.sheet ?? null } : {}),
        },
      },
    })) as DataTable;
    const names = table.headers.map((name) => name.trim());
    if (!names.length || names.some((n) => !n) || new Set(names).size !== names.length || table.rows.length > runLimit)
      throw Error();
    return table.rows.map((row) => Object.fromEntries(names.map((name, i) => [name, row.cells[i] ?? ''])));
  }
  const sample = props.project.samples.tables[Number(data.value.slice('sample:'.length))];
  if (!sample || sample.rows > runLimit) throw Error();
  const out = (await call('runTool', {
    kind: 'api.sample',
    handles: [],
    params: { definition: props.project.samples, format: 'json', job: crypto.randomUUID() },
  })) as { tables: { name: string; rows: Record<string, unknown>[] }[] };
  const records = out.tables.find((t) => t.name === sample.name)?.rows;
  if (!records || records.length !== sample.rows) throw Error();
  return records.map((record) => Object.fromEntries(Object.entries(record).map(([k, v]) => [k, String(v ?? '')])));
}

async function prepare() {
  if (locked.value) return;
  reset();
  if (
    !Number.isInteger(repeat.value) ||
    repeat.value < 1 ||
    repeat.value > 1000 ||
    !Number.isInteger(parallel.value) ||
    parallel.value < 1 ||
    parallel.value > 50
  ) {
    status.value = 'Choose 1 to 1,000 repeats and 1 to 50 at once.';
    return;
  }
  reviewing.value = true;
  emit('running', true);
  try {
    const records = await load();
    if (!records || closed) return;
    if (!records.length || records.length * order.value.length * repeat.value > runLimit) {
      status.value = 'Choose at least one row and reduce the run to 10,000 requests or fewer.';
      return;
    }
    const batch = Array.from({ length: repeat.value }, () => records).flat();
    try {
      review.value = { ...reviewRun(props.project, props.environment, order.value, batch, props.secrets), batch };
      await nextTick();
      preview.value?.focus();
    } catch (e) {
      status.value = e instanceof Error ? e.message : 'Check the request settings and try again.';
    }
  } catch {
    status.value =
      data.value === 'sheet'
        ? 'Could not read the saved sheet. Use up to 10,000 rows with unique headings.'
        : data.value === 'csv'
          ? 'Could not read the CSV. Choose up to 10,000 rows with unique column names.'
          : 'Could not prepare the sample rows. Check the sample fields and reduce the table to 10,000 rows.';
  } finally {
    reviewing.value = false;
    emit('running', false);
  }
}

function stop() {
  cancelled.value = true;
  for (const operation of active) void cancelApi(operation).catch(() => {});
}

async function start() {
  const plan = review.value;
  if (locked.value || !plan || (plan.changes.length && !approved.value)) return;
  busy.value = true;
  emit('running', true);
  cancelled.value = false;
  progress.value = 0;
  const table = answerTable();
  const runId = crypto.randomUUID();
  let failed = false;
  type Line = NonNullable<ReturnType<NonNullable<typeof log>['add']>>;
  const lines = new WeakMap<Reply, Line>();
  try {
    rows.value = await runRows(
      props.project,
      props.environment,
      order.value,
      plan.batch,
      props.secrets,
      parallel.value,
      async (request, secrets, preview) => {
        const operation = crypto.randomUUID();
        const line = log?.add(preview, secrets);
        active.add(operation);
        try {
          const reply = await sendApi(request, secrets, operation, props.environmentId ?? environment.value.name, {
            protected: environment.value.protected,
            run: true,
            hosts: plan.hosts,
            runId,
          });
          line?.answered(reply);
          if (line) lines.set(reply, line);
          return reply;
        } catch (e) {
          line?.failed(cancelled.value ? 'Cancelled' : explain(asError(e)).title);
          throw e;
        } finally {
          active.delete(operation);
        }
      },
      () => cancelled.value,
      (row, reply, secrets) => {
        progress.value++;
        table.collect(row, reply, secrets);
        if (reply) {
          if (!row.ok) lines.get(reply)?.failed(row.problem);
          if (!row.ok && failures.size < 100 && reply.body.length <= 65536) failures.set(row, reply);
          else void releaseReply(reply);
        }
      },
      {
        hosts: plan.hosts,
        stopOnFailure: stopFirst.value,
        stop: () => {
          failed = true;
          stop();
        },
      },
    );
    if (!cancelled.value) answers.value = table.finish(rows.value);
    status.value = failed
      ? 'Stopped at the first failure. Open the request to check it.'
      : cancelled.value
        ? 'Cancelled. Only finished requests are shown.'
        : 'Run complete.';
  } catch {
    status.value = 'Could not finish the run. Review the request settings and try again.';
  } finally {
    review.value = undefined;
    approved.value = false;
    busy.value = false;
    emit('running', false);
  }
}

function open(row: RunResult) {
  const answer = failures.get(row) ?? null;
  failures.delete(row);
  emit('open', row.index, answer);
}

async function report(format: ReportFormat) {
  if (locked.value) return;
  saving.value = true;
  try {
    const grant = await call('pickSave', { name: 'Results.' + format });
    if (!grant || closed) return;
    await call('runTool', {
      kind: 'devtools.save',
      handles: [],
      saveGrant: grant.grant,
      params: { tool: 'text', content: reportFile(rows.value, format) },
    });
    status.value = 'Report saved.';
  } catch {
    status.value = 'Could not save this report. Choose a new file name.';
  } finally {
    saving.value = false;
  }
}

function local(origin: string) {
  return ['127.0.0.1', 'localhost', '[::1]'].includes(new URL(origin).hostname);
}
onBeforeUnmount(() => {
  closed = true;
  stop();
  discardAnswers();
});
</script>

<template>
  <section class="runner scroll" aria-label="Run folder">
    <div class="stack setup">
      <strong>Run in this order</strong>
      <p v-if="data === 'sheet'" class="hint">
        Only the selected request runs, once per saved row. Check the names and addresses before sending.
      </p>
      <label v-else
        >Folder<select v-show="data !== 'sheet'" class="select" v-model="folder" :disabled="locked" aria-label="Run folder">
          <option v-for="name in folders" :key="name" :value="name">{{ name || 'All requests' }}</option>
        </select></label
      >
      <ol class="scroll" tabindex="0" aria-label="Request order">
        <li v-for="index in order" :key="index">
          <b :data-method="project.requests[index]?.method">{{ project.requests[index]?.method }}</b>
          {{ project.requests[index]?.name }}
        </li>
      </ol>
      <label
        >Run once per row<select class="select" aria-label="Run once per row" v-model="data" :disabled="locked">
          <option value="">No table</option>
          <option value="csv">CSV file</option>
          <option v-if="input" value="sheet">{{ input.file.name }} · Saved rows</option>
          <option v-for="(table, i) in project.samples.tables" :key="i" :value="'sample:' + i">
            {{ table.name }} · {{ table.rows }} rows
          </option>
        </select></label
      >
      <p v-if="data" class="hint">
        Use column names as variables. {{ data === 'csv' ? 'Choose a CSV with headings when reviewing the run.' : '' }}
      </p>
      <div class="counts">
        <label
          >Repeat<input
            class="input"
            type="number"
            aria-label="Repeat"
            min="1"
            max="1000"
            v-model.number="repeat"
            :disabled="locked"
        /></label>
        <label
          >Rows at once<input
            class="input"
            type="number"
            aria-label="Rows at once"
            min="1"
            max="50"
            v-model.number="parallel"
            :disabled="locked"
        /></label>
      </div>
      <label class="toggle"><input type="checkbox" v-model="stopFirst" :disabled="locked" />Stop at the first failure</label>
      <button v-if="!busy" type="button" class="btn" :disabled="locked || !order.length" @click="prepare">Review run</button>
      <button v-else type="button" class="btn" :disabled="cancelled" @click="stop">Cancel run</button>
    </div>
    <div class="stack output">
      <template v-if="review">
        <strong tabindex="-1" ref="preview">{{ review.batch.length * order.length }} requests · {{ environment.name }}</strong>
        <div class="stack targets">
          <strong>Servers for this run</strong>
          <ul class="selectable">
            <li v-for="host in review.hosts" :key="host">
              {{ host }}
              <span v-if="local(host)" class="hint"> · Sends to this computer</span>
              <b v-else-if="host.startsWith('http:')" class="warning"> · Not encrypted</b>
            </li>
          </ul>
        </div>
        <label v-if="review.changes.length" class="toggle"
          ><input type="checkbox" v-model="approved" aria-label="Confirm protected changes" :disabled="busy" />Allow
          {{ review.changes.join(', ') }} in the protected environment {{ environment.name }} for this run</label
        >
        <div v-if="!busy">
          <button class="btn" type="button" @click="start" :disabled="!!review.changes.length && !approved">Run</button>
        </div>
      </template>
      <p role="status" class="hint">{{ busy ? progress + ' finished' : reviewing ? 'Preparing the rows…' : status }}</p>
      <template v-if="rows.length">
        <strong>{{ description }}</strong>
        <RunChart :rows="rows" />
        <div class="reports">
          <SendTo v-if="answers" title="API answers" :records="() => answers!" />
          <button v-if="answers" type="button" class="btn" @click="openReviewedTable(answers, undefined, true)">
            Open answers as table
          </button>
          <button type="button" class="btn" @click="openReviewedTable(reportTable(rows), undefined, true)">Open as table</button>
          <button type="button" class="btn" :disabled="saving" @click="report('csv')">Save table</button>
          <button type="button" class="btn" :disabled="saving" @click="report('html')">Save HTML</button>
          <button type="button" class="btn" :disabled="saving" @click="report('xml')">Save JUnit</button>
        </div>
        <p class="hint">Reports use request numbers only. Open a failed request to review it.</p>
        <div v-if="rows.length > pageSize" class="reports">
          <button class="btn" type="button" :disabled="!page" @click="page--">Previous</button>
          <span>{{ page * pageSize + 1 }}–{{ page * pageSize + visible.length }} of {{ rows.length }}</span>
          <button class="btn" type="button" :disabled="(page + 1) * pageSize >= rows.length" @click="page++">Next</button>
        </div>
        <table>
          <thead>
            <tr>
              <th>Row</th>
              <th>Request</th>
              <th>Result</th>
              <th>Status</th>
              <th>Time</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="row in visible" :key="row.row + '-' + row.index">
              <td>{{ row.row + 1 }}</td>
              <td>
                <button type="button" class="btn quiet" @click="open(row)">
                  {{ row.index + 1 }} · {{ project.requests[row.index]?.name }}
                </button>
                <p v-if="row.problem" class="hint">{{ row.problem }}</p>
              </td>
              <td :class="{ failed: !row.ok }">{{ row.ok ? 'Passed' : 'Failed' }}</td>
              <td>{{ row.status || '—' }}</td>
              <td>{{ row.elapsed }} ms</td>
            </tr>
          </tbody>
        </table>
      </template>
      <template v-else-if="!review && !status && !reviewing">
        <strong>Review before running</strong>
        <p class="hint">
          Choose requests and rows, then review every server they will contact. Each row runs in order with its own kept values.
        </p>
      </template>
    </div>
  </section>
</template>

<style scoped>
.runner {
  display: grid;
  grid-template-columns: minmax(230px, 30%) minmax(0, 1fr);
  flex: 1;
  min-width: 0;
  min-height: 0;
  align-items: start;
}
.setup,
.output {
  padding: 16px;
}
.setup {
  border-right: 1px solid var(--line);
  align-self: stretch;
}
label {
  display: grid;
  gap: 8px;
  min-width: 0;
}
.select,
.input {
  width: 100%;
  min-width: 0;
}
.counts {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}
.reports,
.toggle {
  display: flex;
  align-items: center;
  gap: 8px;
}
.reports {
  flex-wrap: wrap;
}
table {
  text-align: left;
  font-size: 13px;
  border-collapse: collapse;
  font-variant-numeric: tabular-nums;
}
th,
td {
  border-bottom: 1px solid var(--line);
  padding: 4px;
}
th:not(:nth-child(2)),
td:not(:nth-child(2)) {
  white-space: nowrap;
  width: 1%;
}
td .btn {
  white-space: normal;
  text-align: left;
  overflow-wrap: anywhere;
  padding: 4px;
}
ol,
ul {
  margin: 0;
  padding-left: 24px;
}
ol {
  max-height: 150px;
}
li {
  margin-block: 4px;
  overflow-wrap: anywhere;
}
ol b {
  font-size: 12px;
}
.warning,
[data-method='POST'] {
  color: var(--warn);
}
[data-method='GET'] {
  color: var(--tint-ink);
}
[data-method='PUT'],
[data-method='PATCH'] {
  color: var(--api-blue);
}
.failed,
[data-method='DELETE'] {
  color: var(--danger);
}
@container api (max-width:670px) {
  .runner {
    grid-template-columns: minmax(0, 1fr);
  }
  .setup {
    border: 0;
    border-bottom: 1px solid var(--line);
  }
}
</style>
