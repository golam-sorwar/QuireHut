<script lang="ts">
import type { Entry } from './schema';
// Kept while the project is open, so that another tab of the request does not ask the server again.
// The address is a part of what was asked, so another server never shows the fields of the one before.
const read = new WeakMap<object, { address: string; list: Entry[] }>();
</script>
<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, toRaw } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { asError } from '@/lib/bridge';
import { explain } from '@/lib/format';
import { wholeReply, withCaptured } from './checks';
import { cancelApi, displayTarget, sendApi } from './dispatch';
import { prepare, readyRequest } from './request';
import { releaseReply } from './runner';
import { question, readSchema } from './schema';
import { useSession } from './session';
/** Lists what a GraphQL server can be asked. The server is contacted only after a press. */
const props = defineProps<{ blocked: boolean }>();
const emit = defineEmits<{ insert: [text: string, group: Entry['group']] }>();
const session = useSession();
const { project, selected, request, active, environment, environmentId, credentials, captures, ready, log } = session;
const fields = shallowRef(read.get(toRaw(request.value))),
  problem = ref(''),
  query = ref(''),
  shown = ref(''),
  operation = ref('');
const server = computed(() => ready.value.preview.address);
const entries = computed(() => (fields.value?.address === server.value ? fields.value.list : undefined));
const most = 100;
const found = computed(() => {
  const q = query.value.trim().toLowerCase();
  return (entries.value ?? []).filter(
    (e) => !q || e.name.toLowerCase().includes(q) || e.parts.some((p) => p.name.toLowerCase().includes(q)),
  );
});
let closed = false;
onBeforeUnmount(() => {
  closed = true;
  if (operation.value) void cancelApi(operation.value).catch(() => {});
});
async function ask() {
  if (operation.value || props.blocked) return;
  const target = toRaw(request.value),
    address = server.value;
  const input = prepare(
    { ...readyRequest(project.value, selected.value), method: 'POST', format: 'graphql', body: question, variables: undefined },
    withCaptured(active.value, captures.value.get(environment.value) ?? new Map()),
    credentials,
  );
  problem.value = '';
  if (input.missing.length || input.problems.length) {
    problem.value = 'Enter the missing values of this request first.';
    return;
  }
  operation.value = crypto.randomUUID();
  const line = log.add(input.preview, input.secrets);
  try {
    const first = await sendApi(input.request, input.secrets, operation.value, environmentId.value, {
      source: { schema: selected.value + 1 },
      protected: active.value.protected,
    });
    line.answered(first);
    const reply = await wholeReply(first, () => closed).finally(() => releaseReply(first));
    if (closed) return;
    const list = readSchema(reply.body);
    if (!list) problem.value = 'This server does not describe its fields. It may have turned that off.';
    else {
      fields.value = { address, list };
      read.set(target, fields.value);
    }
  } catch (e) {
    line.failed(explain(asError(e)).title);
    if (!closed) problem.value = explain(asError(e)).title;
  } finally {
    operation.value = '';
  }
}
</script>
<template>
  <section class="schema" aria-label="GraphQL schema">
    <div class="line">
      <input
        v-if="entries"
        v-model="query"
        class="input grow"
        type="search"
        aria-label="Find in schema"
        placeholder="Find a field or type"
      />
      <button
        type="button"
        class="btn"
        :title="entries ? 'Read the fields again' : displayTarget(ready.preview.address)"
        :aria-label="entries ? 'Read the fields again' : undefined"
        :disabled="blocked || !!operation"
        @click="ask"
      >
        <AppIcon :name="entries ? 'retry' : 'import'" :size="16" /><template v-if="!entries">{{
          operation ? 'Asking the server…' : 'Read fields from the server'
        }}</template>
      </button>
    </div>
    <p v-if="problem" class="problem" role="alert">{{ problem }}</p>
    <template v-if="entries">
      <p v-if="!found.length" class="hint" role="status">Nothing found.</p>
      <ul class="scroll">
        <li v-for="entry in found.slice(0, most)" :key="entry.group + entry.name">
          <div class="line">
            <button
              type="button"
              class="entry"
              :aria-expanded="shown === entry.group + entry.name"
              @click="shown = shown === entry.group + entry.name ? '' : entry.group + entry.name"
            >
              <AppIcon :name="shown === entry.group + entry.name ? 'chevron-down' : 'chevron'" :size="14" />
              <b>{{ entry.name }}</b><span class="hint clip" :title="entry.gives">{{
                entry.group === 'Type' ? 'Type' : (entry.group === 'Mutation' ? 'Changes data · ' : '') + entry.gives
              }}</span>
            </button>
            <button
              v-if="entry.text"
              type="button"
              class="btn quiet"
              title="Put into the request"
              :aria-label="'Insert ' + entry.name"
              @click="emit('insert', entry.text, entry.group)"
            >
              <AppIcon name="plus" :size="16" />
            </button>
          </div>
          <div v-if="shown === entry.group + entry.name" class="more">
            <p v-if="entry.about">{{ entry.about }}</p>
            <p v-if="entry.takes" class="hint">Takes {{ entry.takes }}</p>
            <dl v-if="entry.parts.length">
              <template v-for="part in entry.parts" :key="part.name">
                <dt>{{ part.name }}</dt>
                <dd :title="part.about">{{ part.type || part.about }}</dd>
              </template>
            </dl>
          </div>
        </li>
      </ul>
      <p v-if="found.length > most" class="hint">First {{ most }} of {{ found.length }}. Type to find more.</p>
    </template>
  </section>
</template>
<style scoped>
.schema {
  display: flex;
  flex: 0 1 auto;
  flex-direction: column;
  gap: 8px;
  max-height: 50%;
  padding: 8px 12px;
  border-top: 1px solid var(--line);
}
.schema > * {
  margin: 0;
}
.input {
  min-width: 0;
  height: 32px;
}
ul {
  flex: 1;
  min-height: 0;
  padding: 0;
  list-style: none;
}
.entry {
  display: flex;
  flex: 1;
  align-items: center;
  gap: 8px;
  min-width: 0;
  min-height: 28px;
  padding: 0 4px;
  color: var(--ink);
  background: none;
  border: 0;
  border-radius: 4px;
  font: 13px/1.4 var(--mono);
  text-align: left;
  cursor: pointer;
}
.entry:hover {
  background: var(--sunken);
}
.entry b {
  font-weight: 600;
  overflow-wrap: anywhere;
}
.entry svg {
  flex: none;
}
.more {
  padding: 0 4px 8px 24px;
  font-size: 13px;
}
.more p {
  margin: 4px 0;
  overflow-wrap: anywhere;
}
dl {
  display: grid;
  grid-template-columns: minmax(0, 2fr) minmax(0, 3fr);
  gap: 2px 12px;
  margin: 4px 0 0;
  font: 12px/1.6 var(--mono);
}
dt,
dd {
  margin: 0;
  overflow-wrap: anywhere;
}
dd {
  color: var(--muted);
}
</style>
