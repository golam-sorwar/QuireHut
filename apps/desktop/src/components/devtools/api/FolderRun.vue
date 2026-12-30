<script setup lang="ts">
import RunChart from './RunChart.vue';
import SendTo from '@/components/work/SendTo.vue';
import { computed, inject, nextTick, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { ApiProject } from '@/bindings/ApiProject';
import type { MarkdownOpened } from '@/bindings/MarkdownOpened';
import { asError, call } from '@/lib/bridge';
import { explain } from '@/lib/format';
import { defaultImportOptions, type DataTable } from '@/lib/data';
import { activeId, closing, locked as passwordPrompt, openMarkdown, openReviewedTable } from '@/lib/store';
import { rememberOrigin } from '@/lib/sendTo/route';
import {
  dependencies,
  releaseReply,
  reviewRun,
  runLimit,
  runRows,
  waitInterval,
  waitTotal,
  waitTries,
  type RunResult,
  type StepCondition,
  type StepWait,
} from './runner';
import {
  groupNames,
  groupResults,
  reportFile,
  reportMarkdown,
  reportTable,
  rowNumber,
  summary,
  transmission,
  type GroupBy,
  type ReportFormat,
} from './report';
import { interrupted } from './outcome';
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
const review = shallowRef<ReturnType<typeof reviewRun> & { batch: Records; sourceRows?: number[] }>();
const previous = shallowRef<typeof review.value>();
const replay = ref<string[]>([]);
const key = (result: RunResult) => result.row + ':' + result.index;
const latest = computed(() => new Map(rows.value.map((result) => [key(result), result])));
const uncertain = computed(() => [...latest.value.values()].filter((row) => row.outcome === 'uncertain'));
const validParallel = computed(() => Number.isInteger(parallel.value) && parallel.value >= 1 && parallel.value <= 50);
const discardRun = ref(false);
const skip = computed(() => {
  const ids = new Set(latest.value.keys());
  for (const id of replay.value) if (latest.value.get(id)?.outcome === 'uncertain') ids.delete(id);
  return ids;
});
const count = computed(() => (review.value?.batch.length ?? 0) * order.value.length - skip.value.size);
const remaining = computed(
  () => previous.value && (uncertain.value.length || latest.value.size < previous.value.batch.length * order.value.length),
);
const sheetScope = computed(() => {
  const n = props.input?.sourceRows?.length;
  return n === undefined ? 'Saved rows' : n === 1 ? '1 chosen row' : `${n} chosen rows`;
});
const fresh = ref(false);
const showDependencies = ref(false);
const columns = shallowRef<string[]>();
// Conditions and waits are choices of this run, like the repeats and the early stop. They are not saved.
type Gate = StepCondition & StepWait;
const blankGate: Gate = { after: -1, equals: 200, tries: 0, every: 1000, status: 200 };
const gateOpen = ref(false);
const gates = ref<Record<number, Gate>>({});
watch(
  order,
  (list) => {
    for (const index of list) gates.value[index] ??= { ...blankGate };
  },
  { immediate: true },
);
/** The conditions and waits of this run, with a condition that only an earlier step may decide. */
const stepGates = computed(() => {
  const conditions = new Map<number, StepCondition>(),
    waits = new Map<number, StepWait>();
  for (const [position, index] of order.value.entries()) {
    const gate = gates.value[index];
    if (!gate) continue;
    if (gate.after >= 0 && order.value.indexOf(gate.after) < position)
      conditions.set(index, { after: gate.after, equals: gate.equals });
    if (gate.tries > 0) waits.set(index, { tries: gate.tries, every: gate.every, status: gate.status });
  }
  return { conditions, waits };
});
const pollExtra = computed(() => [...stepGates.value.waits.values()].reduce((sum, wait) => sum + wait.tries, 0));
/** The runner repeats these limits too, but the review explains them before anything is sent. */
function checkGates() {
  for (const index of order.value) {
    const gate = gates.value[index];
    if (!gate) continue;
    if (gate.after >= 0 && (!Number.isInteger(gate.equals) || gate.equals < 100 || gate.equals > 599))
      return 'Choose a status from 100 to 599 for a condition.';
    if (!gate.tries) continue;
    if (
      !Number.isInteger(gate.tries) ||
      gate.tries < 1 ||
      gate.tries > waitTries ||
      !Number.isInteger(gate.every) ||
      gate.every < 10 ||
      gate.every > waitInterval ||
      gate.tries * gate.every > waitTotal
    )
      return 'Choose a wait of 1 to 20 tries, 10 to 5000 ms apart, and up to a minute in total.';
    if (!Number.isInteger(gate.status) || gate.status < 100 || gate.status > 599)
      return 'Choose a status from 100 to 599 to wait for.';
  }
  return '';
}
const inputs = computed(() => {
  const skipped = new Map<number, number>();
  if (review.value)
    for (const id of skip.value) {
      const index = latest.value.get(id)!.index;
      skipped.set(index, (skipped.get(index) ?? 0) + 1);
    }
  return dependencies(props.project, props.environment, order.value, props.secrets, data.value ? columns.value : [], {
    fresh: fresh.value,
    skipped,
    rows: review.value?.batch.length,
    conditions: stepGates.value.conditions,
  });
});
const grouping = ref<GroupBy>('request');
const groups = computed(() => groupResults(rows.value, grouping.value));
// A replay is a separate attempt, even for the same request and source row.
const included = shallowRef(new Set<number>());
const required = computed(() => rows.value.flatMap((row, i) => (row.outcome === 'uncertain' ? [i] : [])));
const includeAll = computed({
  get: () => included.value.size === rows.value.length,
  set: (all: boolean) => (included.value = new Set(all ? rows.value.keys() : required.value)),
});
watch(rows, () => {
  includeAll.value = true;
});
const reviewed = ref('');
const reportPreview = ref<HTMLElement>();
watch([rows, included, grouping, busy], () => {
  reviewed.value = '';
});
async function reviewReport() {
  if (locked.value || !included.value.size) return;
  const planned = (previous.value?.batch.length ?? 0) * order.value.length;
  const chosen = rows.value.filter((_, i) => included.value.has(i));
  reviewed.value = reportMarkdown(chosen, grouping.value, Math.max(0, planned - latest.value.size), rows.value.length);
  await nextTick();
  reportPreview.value?.focus();
}
let closed = false;
let revision = 0;

function discardAnswers() {
  for (const reply of failures.values()) void releaseReply(reply);
  failures.clear();
}

function reset() {
  revision++;
  if (busy.value) return;
  discardRun.value = false;
  review.value = undefined;
  previous.value = undefined;
  replay.value = [];
  approved.value = false;
  status.value = '';
  rows.value = [];
  columns.value = undefined;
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
watch(data, (name) => {
  if (name === 'sheet') repeat.value = 1;
});
// Concurrency and early stopping do not change which writes have already been attempted.
watch(
  [
    folder,
    data,
    repeat,
    fresh,
    () => props.environment,
    () => props.project,
    () => props.secrets,
    () => props.input,
    () => data.value === 'sheet' && props.selected,
    gates,
  ],
  reset,
  { deep: true },
);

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
    if (!names.length || names.some((n) => !n) || new Set(names).size !== names.length) throw Error();
    let chosen = table.rows;
    if (input?.sourceRows !== undefined) {
      const ids = input.sourceRows;
      if (!ids.length || ids.length > runLimit || new Set(ids).size !== ids.length) throw Error();
      const wanted = new Set(ids);
      const matches = new Map<number, DataTable['rows'][number]>();
      for (const row of table.rows)
        if (wanted.has(row.sourceRow)) {
          if (matches.has(row.sourceRow)) throw Error();
          matches.set(row.sourceRow, row);
        }
      chosen = ids.map((id) => {
        const row = matches.get(id);
        if (!Number.isSafeInteger(id) || id < 1 || !row) throw Error();
        return row;
      });
    }
    if (chosen.length > runLimit) throw Error();
    return chosen.map((row) => Object.fromEntries(names.map((name, i) => [name, row.cells[i] ?? ''])));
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
  if (locked.value || uncertain.value.length) return;
  reset();
  const current = revision;
  if (!Number.isInteger(repeat.value) || repeat.value < 1 || repeat.value > 1000 || !validParallel.value) {
    status.value = 'Choose 1 to 1,000 repeats and 1 to 50 at once.';
    return;
  }
  const problem = checkGates();
  if (problem) {
    status.value = problem;
    return;
  }
  reviewing.value = true;
  emit('running', true);
  try {
    const records = await load();
    if (!records || closed || current !== revision) return;
    if (!records.length || records.length * (order.value.length + pollExtra.value) * repeat.value > runLimit) {
      status.value = 'Choose at least one row and reduce the run to 10,000 requests or fewer.';
      return;
    }
    columns.value = Object.keys(records[0]!);
    const batch = Array.from({ length: repeat.value }, () => records).flat();
    try {
      const sourceRows = data.value === 'sheet' ? props.input?.sourceRows?.slice() : undefined;
      review.value = {
        ...reviewRun(props.project, props.environment, order.value, batch, props.secrets, fresh.value),
        batch,
        sourceRows,
      };
      await nextTick();
      preview.value?.focus();
    } catch (e) {
      status.value = e instanceof Error ? e.message : 'Check the request settings and try again.';
    }
  } catch {
    status.value =
      data.value === 'sheet'
        ? 'Could not match the saved rows. Check the sheet and choose up to 10,000 rows with unique headings again.'
        : data.value === 'csv'
          ? 'Could not read the CSV. Choose up to 10,000 rows with unique column names.'
          : 'Could not prepare the sample rows. Check the sample fields and reduce the table to 10,000 rows.';
  } finally {
    reviewing.value = false;
    emit('running', false);
  }
}

async function resume() {
  if (locked.value || !previous.value) return;
  discardRun.value = false;
  replay.value = [];
  approved.value = false;
  review.value = previous.value;
  await nextTick();
  preview.value?.focus();
}

function stop() {
  cancelled.value = true;
  for (const operation of active) void cancelApi(operation).catch(() => {});
}

async function start() {
  const plan = review.value;
  if (
    locked.value ||
    !validParallel.value ||
    !plan ||
    !count.value ||
    count.value + pollExtra.value * plan.batch.length + rows.value.length > runLimit ||
    (plan.changes.length && !approved.value)
  )
    return;
  const current = revision;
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
    const attempts = await runRows(
      props.project,
      props.environment,
      order.value,
      plan.batch,
      props.secrets,
      parallel.value,
      async (request, secrets, preview, index) => {
        const operation = crypto.randomUUID();
        const line = log?.add(preview, secrets);
        active.add(operation);
        try {
          const reply = await sendApi(request, secrets, operation, props.environmentId ?? environment.value.name, {
            source: { run: index + 1 },
            protected: environment.value.protected,
            run: true,
            hosts: plan.hosts,
            runId,
          });
          line?.answered(reply);
          if (line) lines.set(reply, line);
          return reply;
        } catch (e) {
          line?.failed(cancelled.value ? 'Cancelled' : explain(asError(e)).title, interrupted(request.method, e));
          throw e;
        } finally {
          active.delete(operation);
        }
      },
      () => cancelled.value,
      (row, reply, secrets) => {
        progress.value++;
        if (plan.sourceRows) row.sourceRow = plan.sourceRows[row.row];
        // A step that a condition skipped sent nothing, so it does not disturb the table of answers.
        if (row.outcome !== 'notSent') table.collect(row, reply, secrets);
        if (reply) {
          if (!row.ok) lines.get(reply)?.failed(row.problem);
          if (!closed && !row.ok && failures.size < 100 && reply.body.length <= 65536) failures.set(row, reply);
          else void releaseReply(reply);
        }
      },
      {
        hosts: plan.hosts,
        chains: plan.chains,
        skip: skip.value,
        stopOnFailure: stopFirst.value,
        conditions: stepGates.value.conditions,
        waits: stepGates.value.waits,
        stop: () => {
          failed = true;
          stop();
        },
      },
    );
    rows.value = [...rows.value, ...attempts];
    previous.value = current === revision ? plan : undefined;
    answers.value = cancelled.value ? null : table.finish(rows.value);
    status.value = failed
      ? 'Stopped at the first failure. Open the request to check it.'
      : cancelled.value
        ? 'Cancelled. Every started request is shown.'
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

async function editMarkdown(event: MouseEvent) {
  const text = reviewed.value;
  if (!text || locked.value || closing.value || passwordPrompt.value) return;
  const origin = { id: activeId.value, focus: event.currentTarget as HTMLElement };
  saving.value = true;
  try {
    const opened = (await call('markdown', {
      ask: { act: 'new', name: 'Results.md', text, received: true },
    })) as MarkdownOpened;
    if (closed || text !== reviewed.value || origin.id !== activeId.value || closing.value || passwordPrompt.value) {
      await call('markdown', { ask: { act: 'close', session: opened.session } });
      return;
    }
    openMarkdown(opened);
    rememberOrigin(origin);
  } catch {
    status.value = 'Could not open the report. Try again or save the Markdown file.';
  } finally {
    saving.value = false;
  }
}

async function report(format: ReportFormat | 'md') {
  if (locked.value || (format === 'md' && !reviewed.value)) return;
  const source = rows.value,
    text = reviewed.value;
  saving.value = true;
  try {
    const grant = await call('pickSave', { name: 'Results.' + format });
    if (!grant || closed || source !== rows.value || (format === 'md' && text !== reviewed.value)) return;
    await call('runTool', {
      kind: 'devtools.save',
      handles: [],
      saveGrant: grant.grant,
      params: { tool: 'text', content: format === 'md' ? text : reportFile(source, format) },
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
        {{ sheetScope }} · Only the selected request runs, once per row. Check the names and addresses before sending.
      </p>
      <label v-else
        >Folder<select
          v-show="data !== 'sheet'"
          class="select"
          v-model="folder"
          :disabled="locked || !!uncertain.length"
          aria-label="Run folder"
        >
          <option v-for="name in folders" :key="name" :value="name">{{ name || 'All requests' }}</option>
        </select></label
      >
      <ol class="scroll" tabindex="0" aria-label="Request order">
        <li v-for="index in order" :key="index" :value="index + 1">
          <b :data-method="project.requests[index]?.method">{{ project.requests[index]?.method }}</b>
          {{ project.requests[index]?.name }}
        </li>
      </ol>
      <button type="button" class="btn" :aria-expanded="showDependencies" @click="showDependencies = !showDependencies">
        {{ showDependencies ? 'Hide dependencies' : 'Check dependencies' }}
      </button>
      <section v-if="showDependencies" aria-label="Request dependencies" class="stack">
        <p class="hint">Local check only. A request gives values only if it runs and passes. Skipped steps give none.</p>
        <ul class="scroll compact" tabindex="0">
          <li v-for="step in inputs" :key="step.index">
            <strong>Request {{ step.index + 1 }}</strong>
            <span v-if="step.skipped === review?.batch.length && step.skipped" class="warning"> · Skipped</span>
            <span v-else-if="step.skipped" class="warning">
              · Skipped for {{ step.skipped }} of {{ review?.batch.length }} rows</span
            >
            <p v-if="step.gate">{{ step.gate }}</p>
            <p>Needs: {{ step.needs.join('; ') || 'none' }}</p>
            <p>Gives: {{ step.gives.join('; ') || 'none' }}</p>
          </li>
        </ul>
      </section>
      <label
        >Run once per row<select
          class="select"
          aria-label="Run once per row"
          v-model="data"
          :disabled="locked || !!uncertain.length"
        >
          <option value="">No table</option>
          <option value="csv">CSV file</option>
          <option v-if="input" value="sheet">{{ input.file.name }} · {{ sheetScope }}</option>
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
            :disabled="locked || data === 'sheet' || !!uncertain.length"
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
      <label class="toggle">
        <input type="checkbox" aria-label="Fresh values per row" v-model="fresh" :disabled="locked || !!uncertain.length" />
        Fresh values per row
      </label>
      <p v-if="fresh || showDependencies" class="hint">
        <span v-pre>{{ chain.uuid }} and {{ chain.timestamp }}</span> (Unix seconds) stay the same for one row, including a
        replay. Each repeat starts fresh. Don’t use them for the server address.
      </p>
      <label class="toggle">
        <input type="checkbox" aria-label="Conditions and waits" v-model="gateOpen" :disabled="locked || !!uncertain.length" />
        Conditions and waits
      </label>
      <template v-if="gateOpen">
        <p class="hint">
          A condition skips a step in this run. A wait repeats the same request at a fixed interval until its status matches,
          within its tries.
        </p>
        <div v-for="(index, position) in order" :key="index" class="gate">
          <strong>Request {{ index + 1 }}</strong>
          <label class="gate-row"
            >Only if request
            <select
              class="select"
              :aria-label="'Condition of request ' + (index + 1)"
              v-model.number="gates[index]!.after"
              :disabled="locked"
            >
              <option :value="-1">Always runs</option>
              <option v-for="before in order.slice(0, position)" :key="before" :value="before">Request {{ before + 1 }}</option>
            </select>
            returns
            <input
              class="input"
              type="number"
              min="100"
              max="599"
              :aria-label="'Status of the condition of request ' + (index + 1)"
              v-model.number="gates[index]!.equals"
              :disabled="locked || gates[index]!.after < 0"
          /></label>
          <label class="gate-row"
            >Wait
            <input
              class="input"
              type="number"
              min="0"
              :max="waitTries"
              :aria-label="'Tries of request ' + (index + 1)"
              v-model.number="gates[index]!.tries"
              :disabled="locked"
          /></label>
          <label class="gate-row"
            >tries, every
            <input
              class="input"
              type="number"
              min="10"
              :max="waitInterval"
              :aria-label="'Interval of request ' + (index + 1)"
              v-model.number="gates[index]!.every"
              :disabled="locked || !gates[index]!.tries" />
            ms, until status
            <input
              class="input"
              type="number"
              min="100"
              max="599"
              :aria-label="'Wait status of request ' + (index + 1)"
              v-model.number="gates[index]!.status"
              :disabled="locked || !gates[index]!.tries"
          /></label>
        </div>
      </template>
      <button v-if="remaining && !busy" type="button" class="btn" :disabled="locked" @click="resume">Review remaining</button>
      <p v-if="!validParallel" class="warning">Choose 1 to 50 rows at once.</p>
      <template v-if="uncertain.length && !busy && !review">
        <button v-if="!discardRun" type="button" class="btn" :disabled="locked" @click="discardRun = true">Start over…</button>
        <template v-else>
          <p class="warning">
            Some changes may already have been applied. Starting over clears these results and could repeat those changes.
          </p>
          <button type="button" class="btn" :disabled="locked" @click="discardRun = false">Keep results</button>
          <button type="button" class="btn" :disabled="locked" @click="reset">Clear results and start over</button>
        </template>
      </template>
      <button v-if="!busy && !uncertain.length" type="button" class="btn" :disabled="locked || !order.length" @click="prepare">
        Review run
      </button>
      <button v-if="busy" type="button" class="btn" :disabled="cancelled" @click="stop">Cancel run</button>
    </div>
    <div class="stack output">
      <template v-if="review">
        <strong tabindex="-1" ref="preview"
          >{{ count }} {{ count === 1 ? 'request' : 'requests' }} · {{ environment.name }}</strong
        >
        <template v-if="uncertain.length && !busy">
          <p class="warning">
            These changes may already have been applied. Check the server first. Repeating a change could create a duplicate.
          </p>
          <div class="replays scroll">
            <label v-for="row in uncertain" :key="key(row)" class="toggle">
              <input
                type="checkbox"
                v-model="replay"
                :value="key(row)"
                :aria-label="`Replay row ${rowNumber(row)} request ${row.index + 1}`"
              />
              Repeat row {{ rowNumber(row) }} · request {{ row.index + 1 }} · {{ project.requests[row.index]?.method }}
            </label>
          </div>
        </template>
        <p v-if="count + rows.length > runLimit" class="warning">Keep the run under 10,000 attempts, including repeats.</p>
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
          <button
            class="btn"
            type="button"
            @click="start"
            :disabled="!validParallel || !count || count + rows.length > runLimit || (!!review.changes.length && !approved)"
          >
            Run
          </button>
        </div>
      </template>
      <p role="status" class="hint">{{ busy ? progress + ' finished' : reviewing ? 'Preparing the rows…' : status }}</p>
      <template v-if="rows.length">
        <strong>{{ description }}</strong>
        <RunChart :rows="rows" />
        <label
          >Group results by
          <select class="select" aria-label="Group results by" v-model="grouping" :disabled="locked">
            <option v-for="(name, value) in groupNames" :key="value" :value="value">{{ name }}</option>
          </select>
        </label>
        <ul class="scroll compact" aria-label="Result groups" tabindex="0">
          <li v-for="group in groups" :key="group">{{ group }}</li>
        </ul>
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
        <div class="reports">
          <label class="toggle">
            <input
              type="checkbox"
              v-model="includeAll"
              :indeterminate="!!included.size && !includeAll"
              :disabled="locked || required.length === rows.length"
              aria-label="Include all attempts in report"
            />
            Report: {{ included.size }} of {{ rows.length }} {{ rows.length === 1 ? 'attempt' : 'attempts' }}
          </label>
          <button
            type="button"
            class="btn"
            :disabled="locked || !included.size"
            :aria-expanded="!!reviewed"
            @click="reviewed ? (reviewed = '') : reviewReport()"
          >
            {{ reviewed ? 'Close report' : 'Review report' }}
          </button>
        </div>
        <p v-if="required.length" class="hint">The report always includes changes that may already have been applied.</p>
        <section v-if="reviewed" class="stack" aria-label="Reviewed report">
          <p class="hint">
            Send to Document Studio or a note, or open the words below in Markdown Studio. Request names, addresses, variables,
            messages and answers are left out.
          </p>
          <pre tabindex="0" ref="reportPreview" aria-label="Report preview" class="compact scroll selectable">{{ reviewed }}</pre>
          <div class="reports">
            <SendTo title="API run results" :text="() => reviewed" :markdown="() => reviewed" />
            <button type="button" class="btn" :disabled="locked" @click="editMarkdown">Open in Markdown Studio</button>
            <button type="button" class="btn" :disabled="locked" @click="report('md')">Save Markdown</button>
          </div>
        </section>
        <p class="hint">
          Choose attempts in the Report column. Table, HTML and JUnit exports keep all attempts. Open a failed request to review
          it.
        </p>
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
              <th>Report</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="(row, i) in visible" :key="page * pageSize + i">
              <td>{{ rowNumber(row) }}</td>
              <td>
                <button type="button" class="btn quiet" @click="open(row)">
                  {{ row.index + 1 }} · {{ project.requests[row.index]?.name }}
                </button>
                <p v-if="row.problem" class="hint">{{ row.problem }}</p>
              </td>
              <td :class="{ failed: !row.ok }">
                {{ transmission(row) }}<span v-if="row.outcome === 'answered'"> · {{ row.ok ? 'Passed' : 'Failed' }}</span>
              </td>
              <td>{{ row.status || '—' }}</td>
              <td>{{ row.elapsed }} ms</td>
              <td>
                <input
                  type="checkbox"
                  v-model="included"
                  :value="page * pageSize + i"
                  :disabled="locked || row.outcome === 'uncertain'"
                  :aria-label="`Include attempt ${page * pageSize + i + 1} in report`"
                />
              </td>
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
.compact,
.replays {
  max-height: 180px;
}
pre.compact {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  background: var(--sunken);
  padding: 8px;
}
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
.gate {
  display: grid;
  gap: 4px;
  padding-block: 4px;
  border-bottom: 1px solid var(--line);
}
.gate-row {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
  color: var(--muted);
}
.gate-row .select,
.gate-row .input {
  flex: 1;
  min-width: 0;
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
