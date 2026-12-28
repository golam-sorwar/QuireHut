<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { ApiCheck } from '@/bindings/ApiCheck';
import type { OpenedFile } from '@/bindings/OpenedFile';
import SendTo from '@/components/work/SendTo.vue';
import EmptyScreen from '@/components/work/EmptyScreen.vue';
import AppIcon from '@/components/AppIcon.vue';
import { call } from '@/lib/bridge';
import AnswerViewer from './AnswerViewer.vue';
import { bytes } from '@/lib/format';
import { notify, openReviewedTable } from '@/lib/store';
import { copyToClipboard } from '@/lib/devtools';
import { defaults, format, indexDocument } from '@/lib/studio/document';
import { asTable, checkField } from './response';
import { evaluate, readReply, type Reply } from './checks';
const props = defineProps<{
  response: Reply | null;
  environment: string;
  createMock?: () => void;
  tryExample?: () => void;
  openSheet?: () => Promise<OpenedFile>;
  previous: Reply | null;
  busy: boolean;
  problem: string;
  curl: string;
  checks: ApiCheck[];
}>();
const emit = defineEmits<{ json: [body: string] }>();
const expected = ref(200),
  field = ref(''),
  value = ref('');
const tabs = ['Body', 'Table', 'Headers', 'Cookies', 'Time', 'Compare', 'Checks'] as const;
const tab = ref<(typeof tabs)[number]>('Body'),
  tree = ref(false),
  search = ref(''),
  page = ref(0);
const collapsed = ref(new Set<number>());
const doc = computed(() => (props.response ? readReply(props.response) : null));
const pretty = computed(() => {
  try {
    if (doc.value) return format(doc.value, defaults);
  } catch {
    /* Show original text if indentation would exceed the display limit. */
  }
  return props.response?.body ?? '';
});
const table = computed(() => asTable(doc.value));
const saved = computed(() => props.checks.filter((c) => c.kind !== 'capture'));
const checks = computed(() => (props.response ? evaluate(props.response, saved.value, doc.value).results : []));
function describe(i: number) {
  const item = saved.value[i]!;
  if (item.kind === 'status') return 'Status is ' + item.value;
  if (item.kind === 'kind') return 'Field ' + item.field + ' is a ' + item.value;
  if (item.kind === 'time') return 'Answer in ' + item.value + ' ms or less';
  return checks.value[i]?.label;
}
const highlighted = computed(() => {
  const s = pretty.value;
  if (!doc.value || s.length > 48000) return [{ text: s || 'Empty response', tone: '' }];
  return Array.from(
    s.matchAll(/"(?:[^"\\]|\\.)*"|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?|\b(?:true|false|null)\b|[^"\da-z-]+|[^]/g),
    (m) => {
      const t = m[0];
      const tone = t.startsWith('"')
        ? /^\s*:/.test(s.slice(m.index + t.length, m.index + t.length + 40))
          ? 'key'
          : 'value'
        : /^[-\d]/.test(t)
          ? 'number'
          : '';
      return { text: t, tone };
    },
  );
});
const quick = computed(() =>
  checks.value.length
    ? []
    : [
        { ok: props.response?.status === expected.value, label: 'Status' },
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
    const ms = props.response?.[part];
    return ms == null ? [] : [{ part, ms }];
  }),
);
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
const lines = computed(() =>
  pretty.value.length <= 80000
    ? pretty.value
        .split('\n')
        .map((_, i) => i + 1)
        .join('\n')
    : '',
);
const headers = computed(
  () => props.response?.headers.filter(([name]) => tab.value !== 'Cookies' || name.toLowerCase() === 'set-cookie') ?? [],
);
const rows = computed(() => {
  try {
    return doc.value && props.response ? indexDocument(props.response.body, doc.value) : [];
  } catch {
    return [];
  }
});
const filtered = computed(() => {
  const out = [],
    q = search.value.toLowerCase();
  for (let i = 0; i < rows.value.length; i++) {
    const row = rows.value[i]!;
    if (!q || row.key.toLowerCase().includes(q) || (!row.count && row.preview.toLowerCase().includes(q))) out.push(row);
    if (!q && collapsed.value.has(row.id)) i = row.last;
  }
  return out;
});
const changes = computed(() => {
  if (!props.previous || !props.response) return [];
  const before = props.previous.body.split('\n'),
    after = props.response.body.split('\n');
  const out = [];
  for (let i = 0; i < Math.max(before.length, after.length) && out.length < 100; i++)
    if (before[i] !== after[i]) out.push({ line: i + 1, before: before[i], after: after[i] });
  return out;
});
watch(
  () => props.response,
  () => {
    downloadProblem.value = '';
    tree.value = false;
    collapsed.value.clear();
    search.value = '';
    tab.value = 'Body';
    page.value = 0;
  },
);
watch(search, () => (page.value = 0));
const downloadProblem = ref('');
async function download() {
  const id = props.response?.id;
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
      <span class="grow" />
      <SendTo
        v-if="table || openSheet"
        title="API response"
        :records="table ? () => table! : undefined"
        :open-sheet="!table ? openSheet : undefined"
      />
      <button
        v-if="table"
        type="button"
        class="btn quiet"
        aria-label="Open as table"
        title="Open as table"
        @click="openReviewedTable(table, undefined, true)"
      >
        <AppIcon name="table" :size="18" />
      </button>
      <button
        v-if="createMock"
        type="button"
        class="btn quiet"
        aria-label="Create mock route"
        title="Create mock route"
        @click="createMock"
      >
        <AppIcon name="desktop" :size="16" />
      </button>
      <button
        type="button"
        v-if="doc && rows.length"
        class="btn quiet"
        @click="
          tree = !tree;
          tab = 'Body';
        "
        :aria-label="tree ? 'Show text' : 'Find or fold'"
        :title="tree ? 'Show text' : 'Find or fold'"
      >
        <AppIcon :name="tree ? 'code' : 'tree'" :size="16" />
      </button>
      <button
        type="button"
        v-if="doc"
        class="btn quiet"
        aria-label="Open in JSON Studio"
        title="Open in JSON Studio"
        @click="emit('json', response.body)"
      >
        <AppIcon name="braces" :size="16" />
      </button>
      <button v-if="doc && response.id" type="button" class="btn quiet" title="Download" aria-label="Download" @click="download">
        <AppIcon name="save" :size="16" />
      </button>
      <button
        v-if="!response.binary && !response.more"
        class="btn quiet"
        type="button"
        aria-label="Copy response"
        title="Copy response"
        @click="copy(response.body)"
      >
        <AppIcon name="copy" :size="16" />
      </button>
    </div>
    <div v-if="downloadProblem" role="alert" class="problem">{{ downloadProblem }}</div>
    <div v-if="problem" role="alert" class="problem">
      {{ problem }} <button type="button" v-if="curl" class="btn" @click="copy(curl)">Copy as cURL</button>
    </div>
    <template v-else-if="response">
      <div class="section-tabs" role="group" aria-label="Response sections">
        <button
          v-for="name in tabs"
          :key="name"
          class="btn quiet"
          type="button"
          :disabled="
            (name === 'Table' && !table) ||
            (name === 'Compare' && (!previous || previous.more || previous.binary || response.more || response.binary))
          "
          :aria-pressed="tab === name"
          @click="tab = name"
        >
          {{ name }}
        </button>
      </div>
      <section class="body scroll selectable">
        <AnswerViewer
          v-if="tab === 'Cookies' || (tab === 'Body' && !doc)"
          :response="response"
          :environment="environment"
          :tab="tab"
        />
        <template v-else-if="tab === 'Body'">
          <template v-if="tree">
            <div class="tools">
              <input class="input" type="search" aria-label="Find in response" placeholder="Find in response" v-model="search" />
              <button class="btn" type="button" :disabled="!page" @click="page--">Previous</button>
              <button class="btn" type="button" :disabled="filtered.length <= (page + 1) * 200" @click="page++">Next</button>
            </div>
            <p v-if="!filtered.length" class="hint">No matching fields.</p>
            <div
              class="leaf"
              v-for="row in filtered.slice(page * 200, (page + 1) * 200)"
              :key="row.id"
              :style="{ paddingLeft: Math.min(12, row.depth) * 14 + 'px' }"
            >
              <button
                type="button"
                class="btn quiet"
                v-if="row.count"
                :disabled="!!search"
                :aria-expanded="!collapsed.has(row.id)"
                @click="collapsed.has(row.id) ? collapsed.delete(row.id) : collapsed.add(row.id)"
              >
                <AppIcon :name="collapsed.has(row.id) ? 'chevron' : 'down'" :size="14" />{{ row.key }} ({{ row.count }})
              </button>
              <span v-else>{{ row.key }} · {{ row.preview }}</span>
            </div>
          </template>
          <div v-else class="code">
            <pre v-if="lines" aria-hidden="true" class="numbers">{{ lines }}</pre>
            <pre
              aria-label="Response body"
            ><span v-for="(token,i) in highlighted" :key="i" :class="token.tone">{{token.text}}</span></pre>
          </div>
        </template>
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
        <template v-if="tab === 'Compare' && previous">
          <strong>Previous {{ previous.status }} · Now {{ response.status }}</strong>
          <p class="hint">{{ changes.length ? 'First 100 changed lines' : 'The two bodies match.' }}</p>
          <div v-for="change in changes" :key="change.line">
            <strong>Line {{ change.line }}</strong>
            <div class="bad">− {{ change.before }}</div>
            <div class="good">+ {{ change.after }}</div>
          </div>
        </template>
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
<style scoped src="./parts.css"></style>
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
  padding: 10px 12px;
}
.summary .tools {
  gap: 4px 12px;
  margin-bottom: 8px;
}
.outcome {
  gap: 3px;
  font-size: 12px;
}
.code {
  display: flex;
  gap: 16px;
  min-width: max-content;
}
pre,
.leaf {
  white-space: pre;
  margin: 0;
  font: 13px/1.65 var(--mono);
  color: var(--ink);
}
.numbers {
  color: var(--muted);
  text-align: right;
  user-select: none;
  padding-right: 10px;
  border-right: 1px solid var(--line);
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
.leaf {
  font:
    13px/1.65 ui-monospace,
    SFMono-Regular,
    Menlo,
    Consolas,
    monospace;
}
.key {
  color: var(--api-blue);
}
.value {
  color: var(--tint-ink);
}
.number {
  color: var(--warn);
}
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
