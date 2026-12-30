<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onDeactivated, ref, shallowRef, watch } from 'vue';
import type { ApiField } from '@/bindings/ApiField';
import type { ApiEnvironment } from '@/bindings/ApiEnvironment';
import type { ApiRequest } from '@/bindings/ApiRequest';
import AppIcon from '@/components/AppIcon.vue';
import EmptyScreen from '@/components/work/EmptyScreen.vue';
import { call, native } from '@/lib/bridge';
import { bytes } from '@/lib/format';
import { copyToClipboard } from '@/lib/devtools';
import AreaList from './AreaList.vue';
import FieldList from './FieldList.vue';
import { blankRequest, prepare, type Secrets } from './request';
import { displayTarget, enabled } from './dispatch';
import { live, safeMessage, privateMessage, replay, type Snapshot, type LiveMessage } from './live';
import { messageChecks, messageLines, modes, reviewMessages, selectionLimit, type MessageCheck } from './liveReview';

const props = defineProps<{
  environment: ApiEnvironment;
  environmentId: string;
  credentials: Secrets;
  known: readonly string[];
  initialInbox?: boolean;
}>();
const emit = defineEmits<{ replay: [request: ApiRequest]; target: [label: string] }>();
type Mode = keyof typeof modes;
const mode = ref<Mode>(props.initialInbox ? 'inbox' : 'ws');
const addresses = ref({ ws: 'ws://127.0.0.1:8080/', sse: 'http://127.0.0.1:8080/events', inbox: '' });
const headers = ref<ApiField[]>([]);
const port = ref(0),
  status = ref(200),
  body = ref('{"ok":true}');
const query = ref(''),
  draft = ref(''),
  message = ref(''),
  problem = ref('');
const operation = ref(''),
  activePort = ref(0),
  busy = ref(false),
  saving = ref(false);
const box = ref<HTMLElement>(),
  scroll = ref(0),
  selected = ref<number>();
const messages = shallowRef<LiveMessage[]>([]);
const picked = shallowRef<LiveMessage[]>([]);
const check = ref<MessageCheck>('json'),
  field = ref(''),
  expected = ref('');
const review = shallowRef<ReturnType<typeof reviewMessages>>();
const ready = computed(() =>
  prepare(
    { ...blankRequest(), address: addresses.value[mode.value], headers: headers.value },
    props.environment,
    props.credentials,
  ),
);
const known = computed(() => [...new Set([...props.known, ...ready.value.secrets])]);
const target = computed(() =>
  mode.value === 'inbox' ? 'Sends to this computer' : displayTarget(ready.value.preview.address.replace(/^ws/i, 'http')),
);
const filtered = computed(() => {
  const q = query.value.trim().toLowerCase();
  return q
    ? messages.value.filter((m) => [m.text, m.path, m.method, m.kind].join(' ').toLowerCase().includes(q))
    : messages.value;
});
const outside = computed(() => (query.value ? picked.value.filter((m) => !filtered.value.includes(m)).length : 0));
const rowHeight = 40;
const first = computed(() => Math.max(0, Math.floor(scroll.value / rowHeight) - 6));
const visible = computed(() => filtered.value.slice(first.value, first.value + 60));
const current = computed(() => (selected.value === undefined ? undefined : messages.value.find((m) => m.id === selected.value)));
const nextRequest = computed(() => (current.value && mode.value === 'inbox' ? replay(current.value, secrets()) : null));
const address = computed(() => 'http://127.0.0.1:' + activePort.value);
const clock = new Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit', second: '2-digit' });
const sizeOf = (text: string) => bytes(new TextEncoder().encode(text).length);
let timer: ReturnType<typeof setTimeout> | undefined,
  after = 0,
  used = 0,
  inboxToken = '';
function toggle(item: LiveMessage) {
  if (picked.value.includes(item)) picked.value = picked.value.filter((m) => m !== item);
  else if (picked.value.length < selectionLimit) picked.value = [...picked.value, item].sort((a, b) => a.id - b.id);
}
function secrets() {
  return inboxToken ? [...known.value, inboxToken] : known.value;
}
function runCheck() {
  review.value = reviewMessages(picked.value, mode.value, check.value, field.value, expected.value, secrets());
}
watch([picked, check, field, expected], () => {
  review.value = undefined;
  if (!picked.value.length) check.value = 'json';
});
watch(check, () => {
  field.value = '';
  expected.value = '';
});
function reset() {
  messages.value = [];
  picked.value = [];
  selected.value = undefined;
  scroll.value = 0;
  message.value = '';
  problem.value = '';
  used = 0;
}
function choose(next: Mode) {
  if (operation.value || busy.value) return;
  mode.value = next;
  reset();
  draft.value = '';
  query.value = '';
}
function disconnect() {
  clearTimeout(timer);
  const id = operation.value;
  operation.value = '';
  inboxToken = '';
  activePort.value = 0;
  busy.value = false;
  if (id)
    void live({ act: 'stop', operation: id }).catch(() => {
      problem.value = 'Couldn’t stop the connection. Close API Studio to end this session.';
    });
}
function counted(raw: LiveMessage, values: string[]) {
  const safe = safeMessage(raw, values);
  used += safe.text.length + (safe.path?.length ?? 0);
  return safe;
}
function keep(all: LiveMessage[]) {
  // One array update per batch. Bound both the number of rows and total text.
  let start = 0;
  while (start < all.length && (all.length - start > 10000 || used > 8 * 1024 * 1024)) {
    const drop = all[start++]!;
    used -= drop.text.length + (drop.path?.length ?? 0);
  }
  messages.value = start ? all.slice(start) : all;
  if (start && picked.value.length && picked.value[0]!.id <= all[start - 1]!.id) {
    picked.value = [];
    message.value = 'An older message expired. Select the messages to check again.';
  }
}
// Credentials can be added after disconnect. Cover old rows too, including any pending export.
watch(known, (now, before) => {
  if (!messages.value.length || (now.length === before.length && now.every((value, i) => value === before[i]))) return;
  if (picked.value.length || saving.value) message.value = 'Secret values changed. Select the messages to check again.';
  picked.value = [];
  const values = secrets();
  used = 0;
  keep(messages.value.map((m) => counted(m, values)));
});
function receive(id: string, snapshot: Snapshot) {
  if (id !== operation.value) return false;
  const before = after;
  const follow = !box.value || box.value.scrollHeight - box.value.scrollTop - box.value.clientHeight < rowHeight * 2;
  const incoming: LiveMessage[] = [];
  const values = secrets();
  for (const raw of snapshot.messages) {
    if (raw.id <= after) continue;
    after = raw.id;
    incoming.push(counted(raw, values));
  }
  if (incoming.length) {
    keep(messages.value.concat(incoming));
    if (follow && !query.value)
      void nextTick(() => {
        if (box.value) box.value.scrollTop = box.value.scrollHeight;
      });
  }
  if (snapshot.port) activePort.value = snapshot.port;
  if (snapshot.error)
    problem.value = 'The connection reported an error. Check the address, headers and server before reconnecting.';
  // A socket can close while later pages are still queued in the desktop log.
  const more = after > before && after < (snapshot.latest ?? after);
  if (!snapshot.connected && !more) disconnect();
  return more;
}
function schedule(id: string, backlog = false) {
  if (operation.value !== id) return;
  timer = setTimeout(
    async () => {
      if (operation.value !== id) return;
      try {
        const more = receive(id, await live({ act: 'read', operation: id, after }));
        schedule(id, more);
      } catch {
        if (operation.value === id) {
          disconnect();
          problem.value = 'Connection ended. Check your server and connect again.';
        }
      }
    },
    backlog ? 4 : document.hidden ? 1500 : 400,
  );
}
async function connect() {
  if (!native || operation.value || busy.value) return;
  const input = ready.value;
  problem.value = '';
  if (mode.value === 'inbox') {
    if (
      !Number.isInteger(port.value) ||
      port.value < 0 ||
      port.value > 65535 ||
      !Number.isInteger(status.value) ||
      status.value < 200 ||
      status.value > 599
    ) {
      problem.value = 'Use port 0 to 65535 and an answer status from 200 to 599.';
      return;
    }
    if (privateMessage(body.value, known.value)) {
      problem.value = 'Remove credentials from the inbox answer.';
      return;
    }
  } else {
    if (input.problems.length || input.missing.length || input.request.address !== input.preview.address) {
      problem.value =
        input.problems[0] ??
        (input.missing.length
          ? 'Enter ' + input.missing.join(', ') + ' in Variables or Headers.'
          : 'Use secret values only in headers.');
      return;
    }
    if (!(mode.value === 'ws' ? /^wss?:\/\//i : /^https?:\/\//i).test(input.request.address)) {
      problem.value =
        mode.value === 'ws'
          ? 'Enter an address starting with ws:// or wss://.'
          : 'Enter an address starting with http:// or https://.';
      return;
    }
    if (!enabled.value && target.value !== 'Sends to this computer') {
      problem.value = 'Check the local address or allow requests to other servers in Variables.';
      return;
    }
  }
  reset();
  after = 0;
  query.value = '';
  const id = crypto.randomUUID();
  operation.value = id;
  busy.value = true;
  try {
    const result =
      mode.value === 'inbox'
        ? await live({ act: 'inbox', operation: id, port: port.value, status: status.value, body: body.value })
        : await live({
            act: 'connect',
            operation: id,
            url: input.request.address,
            protocol: mode.value,
            headers: input.request.headers,
            secrets: input.secrets,
            environment: props.environmentId,
            protected: !!props.environment.protected,
          });
    if (operation.value !== id) {
      if (result.connected) void live({ act: 'stop', operation: id }).catch(() => {});
      return;
    }
    if (mode.value === 'inbox') {
      if (!result.inboxToken) throw Error('Missing inbox token.');
      inboxToken = result.inboxToken;
    }
    schedule(id, receive(id, result));
  } catch {
    if (operation.value === id) {
      disconnect();
      problem.value =
        mode.value === 'inbox'
          ? 'Couldn’t start the inbox. Use port 0 for a free port.'
          : 'Couldn’t connect. Check the address, permissions and server.';
    }
  } finally {
    if (operation.value === id) busy.value = false;
  }
}
async function send() {
  const id = operation.value,
    text = draft.value;
  if (!id || busy.value || mode.value !== 'ws' || !text) return;
  if (privateMessage(text, known.value)) {
    problem.value = 'Remove credentials from the message. Use a secret header to sign in.';
    return;
  }
  busy.value = true;
  try {
    receive(id, await live({ act: 'send', operation: id, text }));
    if (operation.value === id) {
      draft.value = '';
      problem.value = '';
    }
  } catch {
    if (operation.value === id) problem.value = 'Couldn’t send the message. Check the connection and try again.';
  } finally {
    if (operation.value === id) busy.value = false;
  }
}
async function save(scope: 'filtered' | 'selected' | 'report') {
  const selection = picked.value,
    result = review.value;
  const rows = scope === 'filtered' ? filtered.value : selection;
  if (saving.value || !rows.length || (scope === 'report' && !result?.report)) return;
  saving.value = true;
  try {
    const content = scope === 'report' ? result?.report : messageLines(rows);
    if (!content) {
      problem.value = 'Choose fewer messages to save up to 8 MiB.';
      return;
    }
    const grant = await call('pickSave', { name: scope === 'report' ? 'Conversation.md' : 'Messages.jsonl' });
    // A project update in the same turn as the picker can revoke even an empty selection.
    await nextTick();
    if (!grant || selection !== picked.value || (scope === 'report' && review.value !== result)) return;
    await call('runTool', { kind: 'devtools.save', handles: [], saveGrant: grant.grant, params: { tool: 'text', content } });
    message.value = scope === 'report' ? 'Saved the conversation report.' : 'Saved the messages.';
  } catch {
    problem.value = 'Couldn’t save the file. Choose a new file name and try again.';
  } finally {
    saving.value = false;
  }
}
async function copy() {
  message.value = (await copyToClipboard(address.value, true)).ok
    ? 'Copied inbox address.'
    : 'Select the inbox address to copy it.';
}
async function copyToken() {
  if (!inboxToken) return;
  const id = operation.value;
  const { ok } = await copyToClipboard(inboxToken, true);
  if (operation.value === id) message.value = ok ? 'Copied the inbox token.' : 'Couldn’t copy the token. Try again.';
}
watch(query, () => {
  scroll.value = 0;
  if (box.value) box.value.scrollTop = 0;
});
watch(target, (label) => emit('target', label), { immediate: true });
watch(
  () => props.environmentId,
  () => {
    disconnect();
    reset();
  },
);
watch(enabled, (allowed) => {
  if (!allowed && target.value !== 'Sends to this computer') disconnect();
});
onDeactivated(() => {
  disconnect();
  picked.value = [];
});
onBeforeUnmount(() => {
  disconnect();
  picked.value = [];
  for (const header of headers.value) props.credentials.delete(header);
});
</script>
<template>
  <section class="live" aria-label="Live connections">
    <AreaList
      v-model:query="query"
      :title="filtered.length.toLocaleString('en-US') + (filtered.length === 1 ? ' message' : ' messages')"
      label="Message list"
      search="Filter messages"
      empty="No messages yet"
      detail="They appear here while you are connected."
      :total="messages.length"
      :found="filtered.length"
    >
      <template #actions>
        <button
          v-if="!picked.length"
          type="button"
          class="btn quiet"
          title="Save filtered messages with text"
          aria-label="Save messages"
          :disabled="!filtered.length || saving"
          @click="save('filtered')"
        >
          <AppIcon name="save" :size="18" />
        </button>
        <button
          type="button"
          class="btn quiet"
          title="Clear messages"
          aria-label="Clear messages"
          :disabled="!messages.length"
          @click="reset"
        >
          <AppIcon name="trash" :size="18" />
        </button>
      </template>
      <template #rows>
        <div
          ref="box"
          class="messages scroll"
          tabindex="0"
          aria-label="Live messages"
          @scroll="scroll = ($event.target as HTMLElement).scrollTop"
        >
          <div :style="{ height: filtered.length * rowHeight + 'px' }">
            <div :style="{ transform: 'translateY(' + first * rowHeight + 'px)' }">
              <div v-for="m in visible" :key="m.id" class="item">
                <input
                  type="checkbox"
                  :aria-label="'Select message ' + m.id"
                  title="Select for checks or saving"
                  :checked="picked.includes(m)"
                  :disabled="picked.length >= selectionLimit && !picked.includes(m)"
                  @change="toggle(m)"
                />
                <button
                  type="button"
                  class="entry"
                  :data-message="m.id"
                  :aria-pressed="m.id === selected"
                  @click="selected = m.id"
                >
                  <AppIcon name="arrow" :size="16" :class="{ received: m.kind !== 'sent' }" />
                  <span class="sr">{{ m.kind === 'sent' ? 'Sent' : 'Received' }}</span>
                  <span class="clip">{{ m.method }} {{ m.path }} {{ m.text }}</span>
                  <time>{{ clock.format(m.at) }}</time>
                </button>
              </div>
            </div>
          </div>
        </div>
      </template>
    </AreaList>
    <div class="details scroll">
      <div class="line" role="group" aria-label="Connection type">
        <button
          class="btn quiet"
          type="button"
          v-for="(label, id) in modes"
          :key="id"
          :aria-pressed="mode === id"
          :disabled="!!operation"
          @click="choose(id)"
        >
          {{ label }}
        </button>
        <span class="hint" role="status">{{ operation ? (busy ? 'Working…' : 'Connected') : 'Disconnected' }}</span>
      </div>
      <div class="line">
        <template v-if="mode === 'inbox'">
          <template v-if="activePort"
            ><strong class="selectable">{{ address }}</strong
            ><button class="btn" type="button" @click="copy">Copy address</button></template
          >
          <template v-else>
            <label
              >Port<input
                type="number"
                class="input num"
                aria-label="Inbox port"
                min="0"
                max="65535"
                v-model.number="port"
                :disabled="!!operation"
            /></label>
            <label
              >Status<input
                type="number"
                class="input num"
                aria-label="Inbox status"
                min="200"
                max="599"
                v-model.number="status"
                :disabled="!!operation"
            /></label>
            <input
              class="input grow"
              aria-label="Inbox answer"
              v-model="body"
              placeholder="Answer text"
              autocomplete="off"
              :disabled="!!operation"
            />
          </template>
        </template>
        <input
          v-else
          class="input grow url"
          aria-label="Live address"
          v-model="addresses[mode]"
          :disabled="!!operation"
          autocomplete="off"
          spellcheck="false"
        />
        <button v-if="operation" type="button" class="btn" @click="disconnect">
          {{ mode === 'inbox' ? 'Stop inbox' : 'Disconnect' }}
        </button>
        <button v-else type="button" class="btn primary" @click="connect">
          {{ mode === 'inbox' ? 'Start inbox' : 'Connect' }}
        </button>
      </div>
      <details v-if="mode !== 'inbox' && !operation">
        <summary>Headers · {{ headers.length }}</summary>
        <FieldList :fields="headers" :secrets="credentials" label="Live header" />
      </details>
      <div v-else-if="mode === 'inbox' && activePort" class="line">
        <span class="hint grow">Set the X-QuireHut-Token header in your local app. The token changes each time you start.</span>
        <button class="btn" type="button" @click="copyToken">Copy token</button>
      </div>
      <p v-else-if="mode === 'inbox' && !activePort" class="hint">Use port 0 to choose a free port on this computer.</p>
      <p v-if="problem" role="alert" class="problem">{{ problem }}</p>
      <p v-else-if="message" role="status" class="hint">{{ message }}</p>
      <section v-if="picked.length" class="review" aria-label="Selected messages">
        <div class="line">
          <strong role="status"
            >{{ picked.length }} selected<span v-if="outside"> · {{ outside }} outside the filter</span></strong
          >
          <span class="hint grow">Check up to {{ selectionLimit }} messages or 2 MiB.</span>
          <button class="btn quiet" type="button" @click="picked = []">Clear selection</button>
          <button class="btn" type="button" :disabled="saving" @click="save('selected')">Save selected messages with text</button>
        </div>
        <div class="line">
          <select v-model="check" class="select" aria-label="Message check">
            <option v-for="(label, key) in messageChecks" :key="key" :value="key">{{ label }}</option>
          </select>
          <input
            v-if="check === 'exists' || check === 'equals'"
            v-model="field"
            class="input"
            aria-label="Message field"
            placeholder="orders.0.id"
            maxlength="4096"
            autocomplete="off"
            spellcheck="false"
          />
          <input
            v-if="check === 'contains' || check === 'equals'"
            v-model="expected"
            class="input"
            aria-label="Expected text"
            placeholder="Expected text"
            maxlength="4096"
            autocomplete="off"
            spellcheck="false"
          />
          <button class="btn" type="button" @click="runCheck">Run check</button>
        </div>
        <p v-if="review?.problem" role="alert" class="problem">{{ review.problem }}</p>
        <template v-if="review?.report">
          <pre class="scroll selectable" aria-label="Conversation report" tabindex="0">{{ review.report }}</pre>
          <div class="line">
            <button class="btn" type="button" :disabled="saving" @click="save('report')">Save report</button>
            <span class="hint">Markdown without message text or check values.</span>
          </div>
        </template>
      </section>
      <article v-if="current" class="message">
        <div class="line">
          <strong class="grow">{{ current.method || (current.kind === 'sent' ? 'Sent' : 'Received') }} {{ current.path }}</strong>
          <span class="hint">{{ clock.format(current.at) }} · {{ sizeOf(current.text) }}</span>
          <button type="button" class="btn quiet" title="Close message" aria-label="Close message" @click="selected = undefined">
            <AppIcon name="close" :size="16" />
          </button>
        </div>
        <pre class="selectable scroll" tabindex="0" aria-label="Message">{{ current.text }}</pre>
        <div v-if="nextRequest" class="line">
          <button type="button" class="btn" @click="emit('replay', nextRequest)">Send again</button>
          <span class="hint grow">Opens it as a request to this computer. The original headers stay here.</span>
        </div>
      </article>
      <EmptyScreen
        v-else-if="!picked.length"
        :sentence="
          messages.length
            ? 'Open a message to read it or select messages to check'
            : operation
              ? 'Waiting for messages'
              : 'Listen to a server'
        "
        detail="Leaving Live closes the connection."
      />
      <div v-if="mode === 'ws'" class="line">
        <textarea
          class="input grow"
          aria-label="Message text"
          v-model="draft"
          placeholder="Write a message"
          rows="2"
          autocomplete="off"
          @keydown.ctrl.enter.prevent="send"
          @keydown.meta.enter.prevent="send"
        ></textarea>
        <button class="btn" type="button" @click="send" :disabled="!operation || busy || !draft">Send message</button>
      </div>
    </div>
  </section>
</template>
<style scoped>
.live {
  display: flex;
  flex: 1;
  min-width: 0;
  min-height: 0;
}
.details {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 12px;
  min-width: 0;
  padding: 16px;
}
.line,
label {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.line .btn[aria-pressed='true'],
.entry[aria-pressed='true'] {
  background: var(--api-soft);
  color: var(--api-ink);
}
.grow {
  flex: 1;
  min-width: 0;
}
.num {
  width: 88px;
}
summary {
  cursor: pointer;
  color: var(--muted);
}
details[open] {
  display: grid;
  gap: 12px;
}
.messages {
  flex: 1;
  min-height: 0;
}
.review {
  display: grid;
  gap: 8px;
}
.review .input {
  flex: 1 1 120px;
  min-width: 0;
}
.review pre {
  max-height: 180px;
}
.item {
  display: flex;
  align-items: center;
  padding-left: 8px;
}
.entry {
  display: grid;
  grid-template-columns: 16px minmax(0, 1fr) auto;
  gap: 8px;
  align-items: center;
  flex: 1;
  min-width: 0;
  height: 40px;
  padding: 0 8px;
  text-align: left;
  background: none;
  border: 0;
  border-bottom: 1px solid var(--line);
}
.entry:hover {
  background: var(--sunken);
}
.entry:focus-visible {
  outline-offset: -2px;
}
.received {
  transform: rotate(180deg);
  color: var(--tint-ink);
}
time {
  color: var(--muted);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}
.message {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 8px;
  min-height: 120px;
  padding-top: 12px;
  border-top: 1px solid var(--line);
}
pre,
.url,
textarea,
.entry .clip {
  font: 13px/1.6 var(--mono);
}
pre {
  flex: 1;
  min-height: 0;
  margin: 0;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
</style>
