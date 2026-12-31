<script setup lang="ts">
import { computed, inject, nextTick, onBeforeUnmount, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { ApiCheck } from '@/bindings/ApiCheck';
import type { OpenedFile } from '@/bindings/OpenedFile';
import SendTo from '@/components/work/SendTo.vue';
import EmptyScreen from '@/components/work/EmptyScreen.vue';
import AppIcon from '@/components/AppIcon.vue';
import { call, asError } from '@/lib/bridge';
import AnswerViewer from './AnswerViewer.vue';
import { bytes, explain } from '@/lib/format';
import { notices, notify, openReviewedTable } from '@/lib/store';
import { copyToClipboard, MASKED_SECRET } from '@/lib/devtools';
import { checkSize, defaults, format, limit } from '@/lib/studio/document';
import { isSheetMarker, sheetMarkers } from '@/lib/studio/sheet';
import { savedSchemas } from '@/lib/studio/library';
import { schemaVerdict } from '@/lib/studio/schema';
import AnswerCompare from './AnswerCompare.vue';
import ExpectedAnswer from './ExpectedAnswer.vue';
import { sessionKey } from './session';
import AnswerText from './AnswerText.vue';
import { answerText, fitsNote } from './answerText';
import { coverDoc, coveredAnswer, coverNode, mergedNames } from './cover';
import { compactJson, type JsonNode, type JsonRead } from '@/lib/exact_json';
import { coverSecrets } from './spelling';
import { nextPage, combinedPages, pageCap, rowCap } from './pages';
import { releaseReply } from './runner';
import OriginalReview from './OriginalReview.vue';
import AnswerTree from './AnswerTree.vue';
import { asTable, checkField, statusWords, stillPage, recordLists, recordRows, type Other } from './response';
import { evaluate, fieldCheck, publicCheck, readReply, wholeReply, type Reply } from './checks';
const props = defineProps<{
  response: Reply | null;
  environment: string;
  addCheck?: (check: ApiCheck) => void;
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
  /** Sends the same request again to one next-page address, when the answer was sent from this request. */
  collect?: (link: string) => Promise<Reply>;
}>();
const emit = defineEmits<{ json: [body: string] }>();
const expected = ref(200),
  field = ref(''),
  value = ref('');
const session = inject(sessionKey, undefined);
const tabs = ['Body', 'Raw', 'Preview', 'Table', 'Headers', 'Cookies', 'Time', 'Compare', 'Expected', 'Checks'] as const;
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
// Copy events inside the isolated preview cannot reach the surrounding answer.
const page = computed(() =>
  complete.value && /^text\/html\b/i.test(response.value!.mime ?? '')
    ? stillPage(coverSecrets(response.value!.body, props.secrets ?? [], MASKED_SECRET))
    : '',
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
      (name !== 'Expected' || session) &&
      (name !== 'Compare' || (complete.value && others.value.length)),
  ),
);
// Whether there is a table is known at once. A long one is only built when it is looked at or handed on.
const lists = computed(() => recordLists(doc.value, props.secrets ?? []));
const listPath = ref('');
watch(
  lists,
  (options) => {
    listPath.value = options.keys().next().value ?? '';
  },
  { immediate: true },
);
const listed = computed(() => lists.value.get(listPath.value));
// The pages that this answer links to, collected into one table after the person asks for it.
const collectedDoc = shallowRef<JsonRead>();
const pageNote = ref('');
const collecting = ref(false);
const stopPages = ref(false);
const pagesOffer = computed(
  () => !!props.collect && complete.value && !!listed.value && (!!nextPage(response.value!) || collecting.value),
);
async function collectAll() {
  const start = response.value && nextPage(response.value);
  if (!props.collect || !start || collecting.value) return;
  collecting.value = true;
  stopPages.value = false;
  pageNote.value = '';
  const first = listed.value;
  const items: JsonNode[] = first && first.root.kind === 'array' ? [...first.root.items] : [];
  const stopped = () =>
    `Stopped with ${fetched} extra ${fetched === 1 ? 'page' : 'pages'} collected. The rows stay in the table.`;
  let fetched = 0;
  try {
    let link: string | null = start;
    while (link) {
      if (stopPages.value) {
        pageNote.value = stopped();
        break;
      }
      if (fetched >= pageCap) {
        pageNote.value = `Stopped at ${pageCap} pages. The server may have more. The rows stay in the table.`;
        break;
      }
      pageNote.value = `Collecting page ${fetched + 1} of up to ${pageCap}…`;
      let reply: Reply;
      try {
        reply = await props.collect(link);
      } catch (error) {
        const why = explain(asError(error)).title;
        pageNote.value = `Could not get page ${fetched + 1}. ${why} The rows collected so far stay in the table.`;
        break;
      }
      fetched++;
      const doc = readReply(reply);
      const list = doc && recordLists(doc, props.secrets ?? []).get(listPath.value);
      void releaseReply(reply);
      if (!list || list.root.kind !== 'array') {
        pageNote.value = `Page ${fetched} has no list like the first page. The rows collected so far stay in the table.`;
        break;
      }
      if (items.length + list.root.items.length > rowCap) {
        pageNote.value = `Stopped at ${items.length} rows. Use a smaller page size to collect the rest.`;
        break;
      }
      items.push(...list.root.items);
      // A stop takes effect after the page that was already on its way, and before the next one.
      if (stopPages.value) {
        pageNote.value = stopped();
        break;
      }
      link = nextPage(reply);
      if (!link)
        pageNote.value = `Collected ${fetched} extra ${fetched === 1 ? 'page' : 'pages'} · ${items.length} rows. No further page.`;
    }
    const whole = combinedPages(items);
    if (!whole) pageNote.value = `The collected ${items.length} rows are too many for one table.`;
    else {
      collectedDoc.value = whole;
      tab.value = 'Table';
    }
  } finally {
    collecting.value = false;
  }
}
watch(listPath, () => {
  // A different list is a different table, so collected pages no longer belong to it.
  collectedDoc.value = undefined;
  pageNote.value = '';
});
function covered() {
  const title = 'Secret values are covered';
  if (!notices.some((notice) => notice.title === title)) notify(title, 'Passwords, tokens and secret variables show as dots.');
}
/** The table that leaves this answer. The one shown here is the answer as it came. */
function tableCopy(editable = true) {
  const copy = asTable(coverDoc(collectedDoc.value ?? listed.value ?? null, props.secrets ?? []), editable);
  if (!copy) throw Error('The covered column names are not unique.');
  if ([copy.headers, ...copy.rows.map((row) => row.cells)].some((row) => row.some((cell) => cell.includes(MASKED_SECRET))))
    covered();
  return copy;
}
function openTable() {
  try {
    openReviewedTable(tableCopy(false), undefined, true);
  } catch {
    notify('Could not open the table', 'Check for duplicate column names after covering private values.');
  }
}
function textCopy() {
  const text = answerText(response.value!, doc.value, props.secrets ?? []);
  if (text.includes(MASKED_SECRET)) covered();
  return text;
}
function share(target: 'json' | 'clipboard') {
  const original = doc.value?.ok ? doc.value.root : undefined;
  const masked = original && coverNode(original, props.secrets ?? []);
  if (original && masked && mergedNames(original, masked)) {
    notify('Could not share the answer', 'Covering private values would merge different field names.', 'error');
    return;
  }
  const text = masked ? compactJson(masked) : coveredAnswer(response.value!.body, doc.value, props.secrets ?? []);
  if (target === 'json') {
    try {
      checkSize(text);
    } catch {
      notify('Could not open in JSON Studio', 'The covered copy exceeds 2 MiB. Try a smaller response.', 'error');
      return;
    }
    emit('json', text);
  } else void copy(text);
  if (text.includes(MASKED_SECRET)) covered();
}
// A selection can begin in the middle of a secret and omit its field name.
// Only let the browser copy fragments of answers that need no covering.
function copySelection(event: ClipboardEvent) {
  if (event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement) return;
  if (
    complete.value &&
    ['Body', 'Raw', 'Table'].includes(tab.value) &&
    !coveredAnswer(response.value!.body, doc.value, props.secrets ?? []).includes(MASKED_SECRET)
  )
    return;
  event.preventDefault();
  notify('Selection not copied', 'Use Copy response to cover private values, or review the original first.');
}
async function sheetCopy() {
  const file = await props.openSheet!();
  covered();
  return file;
}
const saved = computed(() => props.checks.filter((c) => c.kind !== 'capture'));
const checks = computed(() => {
  if (!response.value) return [];
  const secrets = props.secrets ?? [];
  return evaluate(response.value, saved.value, doc.value).results.map((result, i) => {
    const { kind, field, value } = saved.value[i]!;
    if (!result.ok && kind === 'equals' && publicCheck(field, value, secrets)) {
      const actual = fieldCheck(doc.value, field, secrets);
      if (actual) {
        const brief = (text: string) => (text.length > 120 ? text.slice(0, 120) + '…' : text || '""');
        return {
          ...result,
          field,
          detail: `${field ? brief(field) : 'Whole answer'} · Expected ${brief(value)} · Got ${brief(actual.value)}`,
        };
      }
    }
    return { ...result, field: undefined, detail: '' };
  });
});
const foldedTree = useTemplateRef<InstanceType<typeof AnswerTree>>('foldedTree');
// The shelf is read again each time the Checks view opens, so a schema saved elsewhere appears.
const shelf = ref(savedSchemas()),
  schemaName = ref(''),
  schemaText = ref('');
watch(tab, (t) => {
  if (t === 'Checks') shelf.value = savedSchemas();
});
watch(schemaName, (name) => {
  if (name !== 'paste') schemaText.value = shelf.value.find((s) => s.name === name)?.text ?? '';
});
const verdict = computed(() =>
  response.value && schemaText.value.trim() ? schemaVerdict(response.value.body, schemaText.value) : '',
);
const fits = computed(() => verdict.value === 'The answer fits the schema.');
async function showField(field: string) {
  tab.value = 'Body';
  tree.value = true;
  finding.value = false;
  await nextTick();
  await foldedTree.value?.showField(field);
}
function describe(i: number) {
  const item = saved.value[i]!;
  if (!publicCheck(item.field, item.value, props.secrets ?? [])) return checks.value[i]?.label;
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
const openWhole = computed(() => {
  if (!props.openSheet || gathering.value) return;
  if (!doc.value || ((props.response?.more || !listed.value) && recordRows(doc.value))) return sheetCopy;
});
const table = computed(() => asTable(collectedDoc.value ?? listed.value ?? null, !openWhole.value));
const showMarkers = computed(() => table.value?.kinds && table.value.rows.some(({ cells }) => cells.some(isSheetMarker)));
const searchable = computed(() => (tab.value === 'Body' && !!doc.value) || tab.value === 'Raw');
const headers = computed(
  () => response.value?.headers.filter(([name]) => tab.value !== 'Cookies' || name.toLowerCase() === 'set-cookie') ?? [],
);
const downloadProblem = ref('');
const original = ref<'Download' | 'Copy'>();
let current = 0;
watch(
  () => props.response,
  async (reply) => {
    const mine = ++current;
    original.value = undefined;
    downloadProblem.value = '';
    whole.value = early.value = undefined;
    gathering.value = false;
    finding.value = false;
    tab.value = 'Body';
    tree.value = false;
    // A new answer starts its own collection, and one already running stops.
    collectedDoc.value = undefined;
    pageNote.value = '';
    stopPages.value = true;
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
async function acceptOriginal() {
  const action = original.value;
  original.value = undefined;
  if (!action || !response.value) return;
  if (action === 'Copy') return copy(response.value.body);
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
        >{{ response.status }} {{ statusWords[response.status] }}</strong
      >
      <span class="hint">{{ response.elapsed }} ms · {{ bytes(response.bytes) }}</span>
      <div class="uses">
        <SendTo
          v-if="listed || openWhole || fitsNote(response)"
          :key="JSON.stringify([response.id, listPath])"
          title="API response"
          :records="listed && !openWhole ? tableCopy : undefined"
          :open-sheet="openWhole"
          :text="fitsNote(response) ? textCopy : undefined"
        />
        <button v-if="listed" type="button" class="btn quiet" aria-label="Open as table" title="Open as table" @click="openTable">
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
          @click="share('json')"
        >
          <AppIcon name="braces" :size="18" />
        </button>
        <button
          v-if="doc && response.id"
          type="button"
          class="btn quiet"
          title="Download original, including private values"
          aria-label="Download original"
          @click="original = 'Download'"
        >
          <AppIcon name="save" :size="18" />
        </button>
        <button
          v-if="!response.binary && !response.more"
          class="btn quiet"
          type="button"
          aria-label="Copy response"
          title="Copy response with secrets covered"
          @click="share('clipboard')"
        >
          <AppIcon name="copy" :size="18" />
        </button>
      </div>
    </div>
    <label v-if="listed && listPath" class="list-choice"
      >List for table
      <select class="select" aria-label="List for table" v-model="listPath">
        <option v-for="[path, list] in lists" :key="path" :value="path">
          {{ path }} · {{ list.root.kind === 'array' ? list.root.items.length : 0 }} rows
        </option>
      </select>
      <span v-if="lists.size === 100" class="hint">Showing the first 100 lists.</span>
    </label>
    <div v-if="pagesOffer || pageNote" class="list-choice">
      <button
        v-if="pagesOffer"
        type="button"
        class="btn"
        aria-label="Collect all pages"
        @click="collecting ? (stopPages = true) : collectAll()"
      >
        {{ collecting ? 'Stop collecting' : 'Collect all pages' }}
      </button>
      <span v-if="collecting || pageNote" role="status" class="hint">{{ pageNote }}</span>
      <span v-else class="hint">Follows the next page with the same request, up to {{ pageCap }} pages, into one table.</span>
    </div>
    <OriginalReview v-if="original" :action="original" @close="original = undefined" @accept="acceptOriginal" />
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
      <section class="body scroll selectable" @copy="copySelection">
        <p v-if="gathering" class="hint" role="status">Reading the whole answer…</p>
        <AnswerViewer
          v-if="tab === 'Cookies' || (tab === 'Body' && !doc)"
          :response="response"
          :environment="environment"
          :tab="tab"
        />
        <template v-else-if="tab === 'Body' && doc">
          <AnswerTree
            v-if="tree"
            ref="foldedTree"
            v-model:finding="finding"
            :source="response.body"
            :doc="doc"
            :secrets="secrets"
            :add-check="addCheck"
            @copy="copy"
          />
          <AnswerText v-else v-model:finding="finding" :text="pretty" json />
        </template>
        <template v-if="tab === 'Raw'">
          <button type="button" class="btn quiet" @click="original = 'Copy'">Copy original</button>
          <AnswerText v-model:finding="finding" :text="response.body" wrap />
        </template>
        <iframe v-if="tab === 'Preview'" class="page" sandbox="" title="Preview of the page" :srcdoc="page" />
        <template v-if="tab === 'Table' && table">
          <p class="hint">Showing {{ Math.min(100, table.rows.length) }} of {{ table.rows.length }} rows.</p>
          <p v-if="showMarkers" class="hint">{{ sheetMarkers }}</p>
          <table>
            <thead>
              <tr>
                <th v-for="(key, i) in table.headers" :key="i">{{ key }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="row in table.rows.slice(0, 100)" :key="row.sourceRow">
                <td v-for="(cell, i) in row.cells" :key="i">{{ table.kinds && !cell ? 'Missing' : cell }}</td>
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
        <ExpectedAnswer
          v-if="tab === 'Expected' && session"
          :request="session.request.value"
          :environment="session.active.value"
          :status="response.status"
          :reply="response"
          :doc="doc"
          :secrets="secrets ?? []"
        />
        <template v-if="tab === 'Checks'"
          ><div v-if="!checks.length" class="quick">
            <label>Expected status<input type="number" min="100" max="599" class="input" v-model.number="expected" /></label>
            <label>Field<input class="input" placeholder="0.id" v-model="field" /></label>
            <label>Expected value<input class="input" v-model="value" /></label>
          </div>
          <p v-if="!checks.length" class="hint">These try one value now. Add checks to the request to keep them.</p>
          <p v-for="(item, i) in checks" :key="i" :class="item.ok ? 'good' : 'bad'">
            {{ item.ok ? 'Passed' : 'Failed' }} · {{ item.label }}
            <template v-if="item.field !== undefined">
              · {{ item.detail }}
              <button type="button" class="btn quiet" @click="showField(item.field)">Show field</button>
            </template>
          </p>
          <div class="quick">
            <label
              >Check against a schema
              <select class="select" v-model="schemaName" aria-label="Saved schema">
                <option value="">Choose a saved schema…</option>
                <option v-for="s of shelf" :key="s.name" :value="s.name">{{ s.name }}</option>
                <option value="paste">Paste a schema…</option>
              </select>
            </label>
            <textarea
              v-if="schemaName === 'paste'"
              v-model="schemaText"
              class="input"
              aria-label="Pasted schema"
              placeholder='{"type":"object","required":["id"]}'
              rows="3"
              spellcheck="false"
            ></textarea>
          </div>
          <p v-if="verdict" :class="fits ? 'good' : 'bad'">{{ verdict }}</p>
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
.quick textarea.input {
  flex-basis: 100%;
}
.list-choice {
  display: flex;
  flex: none;
  align-items: center;
  padding: 4px 12px;
}
.list-choice .select {
  min-width: 0;
  flex: 1;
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
  font-size: 14px;
}
.headline .btn {
  min-width: 28px;
  min-height: 32px;
  padding: 0 4px;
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
  padding: 8px 12px;
}
.summary {
  border-top: 1px solid var(--line);
  padding: 4px 12px;
}
.summary .tools {
  gap: 4px 12px;
}
.outcome {
  gap: 4px;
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
  padding: 0 8px;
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
  padding: 4px 12px;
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
  padding-left: 24px;
}
li {
  padding-block: 4px;
}
</style>
