<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { ApiCheck } from '@/bindings/ApiCheck';
import type { OpenedFile } from '@/bindings/OpenedFile';
import SendTo from '@/components/work/SendTo.vue';
import EmptyScreen from '@/components/work/EmptyScreen.vue';
import AppIcon from '@/components/AppIcon.vue';
import { call } from '@/lib/bridge';
import AnswerViewer from './AnswerViewer.vue';
import { bytes } from '@/lib/format';
import { notify, openReviewedTable } from '@/lib/store';
import { copyToClipboard, MASKED_SECRET } from '@/lib/devtools';
import { defaults, format, limit } from '@/lib/studio/document';
import AnswerCompare from './AnswerCompare.vue';
import AnswerText from './AnswerText.vue';
import { answerText, fitsNote } from './answerText';
import { coverDoc } from './cover';
import AnswerTree from './AnswerTree.vue';
import { asTable, checkField, stillPage, tableColumns, type Other } from './response';
import { evaluate, readReply, wholeReply, type Reply } from './checks';
const props = defineProps<{
  response: Reply | null;
  environment: string;
  createMock?: () => void;
  tryExample?: () => void;
  openSheet?: () => Promise<OpenedFile>;
  previous: Reply | null;
  /** Earlier answers and saved examples to compare with. */
  others?: readonly Other[];
  busy: boolean;
  problem: string;
  /** Every form of a secret that must not reach a note, a table or a sheet. */
  secrets?: readonly string[];
  curl: string;
  checks: ApiCheck[];
}>();
const emit = defineEmits<{ json: [body: string] }>();
const expected = ref(200),
  field = ref(''),
  value = ref('');
const tabs = ['Body', 'Raw', 'Preview', 'Table', 'Headers', 'Cookies', 'Time', 'Compare', 'Checks'] as const;
const tab = ref<(typeof tabs)[number]>('Body'),
  tree = ref(false),
  finding = ref(false);
// JSON that came in parts is put together, so that it can be read, folded and searched as one.
const whole = shallowRef<Reply>(),
  gathering = ref(false);
const response = computed(() => whole.value ?? props.response);
// A long answer is read before it is shown, so that reading and drawing are two short waits instead of one long one.
const early = shallowRef<{ reply: Reply; doc: ReturnType<typeof readReply> }>();
const doc = computed(() => {
  if (!response.value) return null;
  return early.value?.reply === response.value ? early.value.doc : readReply(response.value);
});
const large = computed(() => (response.value?.body.length ?? 0) > 200000);
const pretty = computed(() => {
  try {
    if (doc.value) return format(doc.value, defaults);
  } catch {
    /* Show original text if indentation would exceed the display limit. */
  }
  return response.value?.body ?? '';
});
const complete = computed(() => !!response.value && !response.value.more && !response.value.binary);
const page = computed(() =>
  complete.value && /^text\/html\b/i.test(response.value!.mime ?? '') ? stillPage(response.value!.body) : '',
);
const others = computed<readonly Other[]>(
  () =>
    props.others ??
    (props.previous && !props.previous.more && !props.previous.binary ? [{ ...props.previous, label: 'Previous answer' }] : []),
);
const shownTabs = computed(() =>
  tabs.filter(
    (name) =>
      (name !== 'Raw' || doc.value) &&
      (name !== 'Preview' || page.value) &&
      (name !== 'Table' || listed.value) &&
      (name !== 'Compare' || (complete.value && others.value.length)),
  ),
);
// Whether there is a table is known at once. A long one is only built when it is looked at or handed on.
const listed = computed(() => !!tableColumns(doc.value));
const table = computed(() => asTable(doc.value));
const covered = () => notify('Secret values are covered', 'Passwords, tokens and secret variables show as dots.');
/** The table that leaves this answer. The one shown here is the answer as it came. */
function tableCopy() {
  const copy = asTable(coverDoc(doc.value, props.secrets ?? []))!;
  if ([copy.headers, ...copy.rows.map((row) => row.cells)].some((row) => row.some((cell) => cell.includes(MASKED_SECRET))))
    covered();
  return copy;
}
function textCopy() {
  const text = answerText(response.value!, doc.value, props.secrets ?? []);
  if (text.includes(MASKED_SECRET)) covered();
  return text;
}
async function sheetCopy() {
  const file = await props.openSheet!();
  covered();
  return file;
}
const saved = computed(() => props.checks.filter((c) => c.kind !== 'capture'));
const checks = computed(() => (response.value ? evaluate(response.value, saved.value, doc.value).results : []));
function describe(i: number) {
  const item = saved.value[i]!;
  if (item.kind === 'status') return 'Status is ' + item.value;
  if (item.kind === 'kind') return 'Field ' + item.field + ' is a ' + item.value;
  if (item.kind === 'time') return 'Answer in ' + item.value + ' ms or less';
  return checks.value[i]?.label;
}
const quick = computed(() =>
  checks.value.length
    ? []
    : [
        { ok: response.value?.status === expected.value, label: 'Status' },
        ...(field.value.trim()
          ? [
              {
                ok: !!doc.value && !doc.value.repeated.length && checkField(doc.value.root, field.value, value.value),
                label: 'Field',
              },
            ]
          : []),
      ],
);
const passed = computed(() => [...quick.value, ...checks.value].filter((c) => c.ok).length);
const timing = computed(() =>
  (['connect', 'wait', 'receive'] as const).flatMap((part) => {
    const ms = response.value?.[part];
    return ms == null ? [] : [{ part, ms }];
  }),
);
// A long answer goes to a sheet as a file, because all its rows at once are too much for the page.
const openWhole = computed(() => ((!listed.value || props.response?.more) && props.openSheet ? sheetCopy : undefined));
const searchable = computed(() => (tab.value === 'Body' && !!doc.value) || tab.value === 'Raw');
const words: Record<number, string> = {
  100: 'Continue',
  101: 'Switching protocols',
  203: 'Non-authoritative information',
  205: 'Reset content',
  206: 'Partial content',
  207: 'Multi-status',
  300: 'Multiple choices',
  303: 'See other',
  307: 'Temporary redirect',
  308: 'Permanent redirect',
  402: 'Payment required',
  406: 'Not acceptable',
  408: 'Request timeout',
  410: 'Gone',
  412: 'Precondition failed',
  413: 'Content too large',
  415: 'Unsupported media type',
  418: "I'm a teapot",
  423: 'Locked',
  501: 'Not implemented',
  504: 'Gateway timeout',
  505: 'HTTP version not supported',
  200: 'OK',
  201: 'Created',
  202: 'Accepted',
  204: 'No content',
  301: 'Moved',
  302: 'Found',
  304: 'Unchanged',
  400: 'Bad request',
  401: 'Unauthorized',
  403: 'Forbidden',
  404: 'Not found',
  405: 'Method not allowed',
  409: 'Conflict',
  422: 'Unprocessable',
  429: 'Too many requests',
  500: 'Server error',
  502: 'Bad gateway',
  503: 'Unavailable',
};
const headers = computed(
  () => response.value?.headers.filter(([name]) => tab.value !== 'Cookies' || name.toLowerCase() === 'set-cookie') ?? [],
);
const downloadProblem = ref('');
let current = 0;
watch(
  () => props.response,
  async (reply) => {
    const mine = ++current;
    downloadProblem.value = '';
    whole.value = early.value = undefined;
    gathering.value = false;
    finding.value = false;
    tab.value = 'Body';
    tree.value = false;
    if (!reply?.more || reply.binary || reply.bytes > limit || !/json/i.test(reply.mime ?? '')) return;
    gathering.value = true;
    const all = await wholeReply(reply, () => mine !== current).catch(() => reply);
    if (mine !== current) return;
    if (!all.more) {
      early.value = { reply: all, doc: readReply(all) };
      await new Promise((next) => setTimeout(next));
      if (mine !== current) return;
    }
    gathering.value = false;
    if (all.more) return;
    whole.value = all;
    // A long answer opens folded into pages, which stays quick to scroll.
    tree.value = large.value && !!doc.value;
  },
  { immediate: true },
);
onBeforeUnmount(() => current++);
async function download() {
  const id = response.value?.id;
  if (!id) return;
  downloadProblem.value = '';
  try {
    const grant = await call('pickSave', { name: 'Response.json' });
    if (grant) await call('apiStudio', { ask: { act: 'download', id, grant: grant.grant } });
  } catch {
    downloadProblem.value = 'Could not download this response. Choose a new file name and try again.';
  }
}
async function copy(text: string) {
  const result = await copyToClipboard(text, true);
  notify(result.ok ? 'Copied' : 'Couldn’t copy', result.ok ? 'Copied to the clipboard.' : 'Select the text to copy it.');
}
</script>
<template>
  <div class="reply">
    <div v-if="response" class="headline">
      <strong>Response</strong>
      <strong class="status" :data-code="Math.floor(response.status / 100)"
        >{{ response.status }} {{ words[response.status] }}</strong
      >
      <span class="hint">{{ response.elapsed }} ms · {{ bytes(response.bytes) }}</span>
      <div class="uses">
        <SendTo
          v-if="listed || openSheet || fitsNote(response)"
          title="API response"
          :records="listed && !openWhole ? tableCopy : undefined"
          :open-sheet="openWhole"
          :text="fitsNote(response) ? textCopy : undefined"
        />
        <button
          v-if="listed"
          type="button"
          class="btn quiet"
          aria-label="Open as table"
          title="Open as table"
          @click="openReviewedTable(tableCopy(), undefined, true)"
        >
          <AppIcon name="table" :size="18" />
        </button>
        <button
          v-if="createMock"
          type="button"
          class="btn quiet"
          aria-label="Create mock route"
          title="Create mock route. The answer becomes an example of the mock server"
          @click="createMock"
        >
          <AppIcon name="desktop" :size="18" />
        </button>
        <button
          type="button"
          v-if="doc"
          class="btn quiet"
          aria-label="Open in JSON Studio"
          title="Open in JSON Studio"
          @click="emit('json', response.body)"
        >
          <AppIcon name="braces" :size="18" />
        </button>
        <button
          v-if="doc && response.id"
          type="button"
          class="btn quiet"
          title="Save as a file"
          aria-label="Download"
          @click="download"
        >
          <AppIcon name="save" :size="18" />
        </button>
        <button
          v-if="!response.binary && !response.more"
          class="btn quiet"
          type="button"
          aria-label="Copy response"
          title="Copy response"
          @click="copy(response.body)"
        >
          <AppIcon name="copy" :size="18" />
        </button>
      </div>
    </div>
    <div v-if="downloadProblem" role="alert" class="problem">{{ downloadProblem }}</div>
    <div v-if="problem" role="alert" class="problem">
      {{ problem }} <button type="button" v-if="curl" class="btn" @click="copy(curl)">Copy as cURL</button>
    </div>
    <template v-else-if="response">
      <div class="section-tabs" role="group" aria-label="Response sections">
        <button
          v-for="name in shownTabs"
          :key="name"
          class="btn quiet"
          type="button"
          :aria-pressed="tab === name"
          @click="tab = name"
        >
          {{ name }}
        </button>
        <span class="grow" />
        <span v-if="searchable" class="views">
          <button
            v-if="tab === 'Body'"
            type="button"
            class="btn quiet"
            :aria-pressed="tree"
            :title="tree ? 'Show as text' : 'Show as a list that folds'"
            aria-label="Fold"
            @click="tree = !tree"
          >
            <AppIcon name="tree" :size="18" />
          </button>
          <button
            type="button"
            class="btn quiet"
            :aria-pressed="finding"
            title="Find in response"
            aria-label="Search response"
            @click="finding = !finding"
          >
            <AppIcon name="search" :size="18" />
          </button>
        </span>
      </div>
      <section class="body scroll selectable">
        <p v-if="gathering" class="hint" role="status">Reading the whole answer…</p>
        <AnswerViewer
          v-if="tab === 'Cookies' || (tab === 'Body' && !doc)"
          :response="response"
          :environment="environment"
          :tab="tab"
        />
        <template v-else-if="tab === 'Body' && doc">
          <AnswerTree v-if="tree" v-model:finding="finding" :source="response.body" :doc="doc" @copy="copy" />
          <AnswerText v-else v-model:finding="finding" :text="pretty" json />
        </template>
        <AnswerText v-if="tab === 'Raw'" v-model:finding="finding" :text="response.body" wrap />
        <iframe v-if="tab === 'Preview'" class="page" sandbox="" title="Preview of the page" :srcdoc="page" />
        <template v-if="tab === 'Table' && table">
          <p class="hint">Showing {{ Math.min(100, table.rows.length) }} of {{ table.rows.length }} rows.</p>
          <table>
            <thead>
              <tr>
                <th v-for="(key, i) in table.headers" :key="i">{{ key }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="row in table.rows.slice(0, 100)" :key="row.sourceRow">
                <td v-for="(cell, i) in row.cells" :key="i">{{ cell }}</td>
              </tr>
            </tbody>
          </table>
        </template>
        <template v-if="tab === 'Headers'">
          <p v-if="!headers.length" class="hint">None returned.</p>

          <dl>
            <template v-for="([key, v], i) of headers" :key="i"
              ><dt>{{ key }}</dt>
              <dd>{{ v }}</dd></template
            >
          </dl>
        </template>
        <template v-if="tab === 'Time'">
          <strong>Total time · {{ response.elapsed }} ms</strong>
          <template v-if="response.redirects?.length">
            <h4>Redirects</h4>
            <ol>
              <li v-for="(hop, i) in response.redirects" :key="i">{{ hop }}</li>
            </ol>
          </template>
          <div v-if="timing.some((t) => t.ms)" class="timing" aria-hidden="true">
            <span v-for="{ part, ms } of timing" :key="part" :class="part" :style="{ flexGrow: ms }"></span>
          </div>
          <div v-for="{ part, ms } of timing" :key="part" class="duration">
            <span :class="part"></span>{{ part }} · {{ ms }} ms
          </div>
        </template>
        <AnswerCompare v-if="tab === 'Compare'" :status="response.status" :body="response.body" :others="others" />
        <template v-if="tab === 'Checks'"
          ><div v-if="!checks.length" class="quick">
            <label>Expected status<input type="number" min="100" max="599" class="input" v-model.number="expected" /></label>
            <label>Field<input class="input" placeholder="0.id" v-model="field" /></label>
            <label>Expected value<input class="input" v-model="value" /></label>
          </div>
          <p v-if="!checks.length" class="hint">These try one value now. Add checks to the request to keep them.</p>
          <p v-for="(item, i) in checks" :key="i" :class="item.ok ? 'good' : 'bad'">
            {{ item.ok ? 'Passed' : 'Failed' }} · {{ item.label }}
          </p>
        </template>
      </section>
    </template>
    <EmptyScreen v-else-if="busy" kind="loading" sentence="Sending…" />
    <EmptyScreen
      v-else
      sentence="Send a request to see its response here."
      :example="tryExample && { label: 'Try an example', run: tryExample }"
    />
    <div v-if="response" class="summary">
      <div role="status" class="tools">
        <strong>{{ passed }} of {{ quick.length + checks.length }} checks passed</strong>
        <span class="outcome" v-for="q of quick" :key="q.label" :class="q.ok ? 'good' : 'bad'"
          ><AppIcon :name="q.ok ? 'check' : 'warning'" :size="15" />{{
            q.ok ? q.label + ' matches' : 'Check the ' + q.label.toLowerCase()
          }}</span
        >
      </div>
      <div v-for="(result, i) in checks" :key="i" class="saved-check">
        <AppIcon :name="result.ok ? 'check' : 'warning'" :class="result.ok ? 'good' : 'bad'" :size="16" />{{ describe(i) }}
      </div>
    </div>
  </div>
</template>
<style scoped>
.reply {
  display: flex;
  flex-direction: column;
  min-width: 0;
  height: 100%;
  overflow: auto;
  overflow-wrap: anywhere;
  font-size: 13px;
}
.headline,
.tools,
.quick,
.outcome {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.headline {
  min-height: 52px;
  padding: 4px 12px;
  gap: 2px 4px;
}
.headline > .hint,
.headline > .status {
  margin-left: 4px;
}
.headline > strong:first-child {
  font-size: 15px;
}
.headline .btn {
  min-width: 28px;
  min-height: 32px;
  padding: 0 5px;
}
.timing {
  display: flex;
  border-radius: 4px;
  overflow: hidden;
  height: 12px;
  margin: 12px 0;
}
.duration {
  display: flex;
  align-items: center;
  gap: 8px;
  line-height: 2;
  font-variant-numeric: tabular-nums;
}
.duration span {
  width: 10px;
  height: 10px;
  border-radius: 2px;
}
.connect {
  background: var(--api-blue);
}
.wait {
  background: var(--api-ink);
}
.receive {
  background: var(--action);
}
.status {
  color: var(--tint-ink);
  background: var(--tint);
  padding: 4px 8px;
  border-radius: 20px;
  font-size: 12px;
}
.status[data-code='3'] {
  background: var(--sunken);
  color: var(--api-blue);
}
.status[data-code='4'] {
  background: var(--warn-tint);
  color: var(--warn);
}
.status[data-code='5'] {
  background: var(--danger-tint);
  color: var(--danger);
}
.tools {
  gap: 4px;
}
.tools .btn {
  font-size: 12px;
  padding: 4px 8px;
  min-height: 30px;
}
.body {
  min-height: 90px;
  flex: 1;
  padding: 10px 12px;
}
.summary {
  border-top: 1px solid var(--line);
  padding: 6px 12px;
}
.summary .tools {
  gap: 4px 12px;
}
.outcome {
  gap: 3px;
  font-size: 12px;
}
pre,
.uses {
  display: flex;
  flex: none;
  margin-left: auto;
}
.uses :deep(.send span) {
  display: none;
}
.views {
  display: flex;
  flex: none;
  gap: 4px;
}
.views .btn {
  padding: 0 6px;
  border-radius: var(--r-s);
}
.page {
  width: 100%;
  height: 100%;
  min-height: 240px;
  background: white;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
}
.good {
  color: var(--tint-ink);
}
.bad {
  color: var(--danger);
}
label {
  display: grid;
  gap: 4px;
  flex: 1;
  min-width: 0;
  font-size: 12px;
  color: var(--muted);
}
input {
  min-width: 0;
  width: 100%;
  color: var(--ink);
}
table {
  border-collapse: collapse;
}
th,
td {
  text-align: left;
  white-space: nowrap;
  padding: 6px 10px;
  border: 1px solid var(--line);
}
th {
  background: var(--sunken);
}
dt {
  font-weight: 600;
}
dd {
  margin: 0 0 8px;
}

pre,
.saved-check {
  display: flex;
  gap: 8px;
  align-items: center;
  min-height: 30px;
}
.summary {
  max-height: 210px;
  overflow: auto;
  flex-shrink: 0;
}
.summary strong {
  color: var(--muted);
}
ol {
  list-style-type: decimal;
  padding-left: 28px;
}
li {
  padding-block: 3px;
}
</style>
