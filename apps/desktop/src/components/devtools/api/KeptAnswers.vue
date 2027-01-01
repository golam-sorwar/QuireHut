<script setup lang="ts">
import { computed, inject, ref, shallowRef, watch } from 'vue';
import type { ApiAnswer } from '@/bindings/ApiAnswer';
import type { ApiAnswerRow } from '@/bindings/ApiAnswerRow';
import { asError, call } from '@/lib/bridge';
import { bytes } from '@/lib/format';
import type { Reply } from './checks';
import { deletions, keptReply } from './kept';
import { sessionKey } from './session';

/** Replies that a person chose to keep on this computer. Nothing is read or written before a button is pressed. */
const props = defineProps<{ reply: Reply; ignored?: Iterable<string>; secrets: readonly string[] }>();
const emit = defineEmits<{ use: [answer: ApiAnswer] }>();
const session = inject(sessionKey, undefined);
const preview = shallowRef<ApiAnswer>(),
  rows = shallowRef<ApiAnswerRow[]>(),
  shown = shallowRef<{ id: string; answer: ApiAnswer }>();
const busy = ref(false),
  message = ref(''),
  problem = ref('');
const when = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' });
const complete = computed(() => !props.reply.more && !props.reply.binary);
function forget() {
  preview.value = undefined;
  rows.value = undefined;
  shown.value = undefined;
  message.value = '';
  problem.value = '';
}
watch(deletions, forget, { flush: 'sync' });
watch(
  () => [props.reply, props.secrets],
  () => (preview.value = undefined),
);
/** Runs one step. A step that ends after the history was cleared must not bring anything back. */
async function step(work: (current: () => boolean) => Promise<void>) {
  if (busy.value) return;
  const before = deletions.value;
  busy.value = true;
  message.value = problem.value = '';
  try {
    await work(() => before === deletions.value);
  } catch (e) {
    const error = asError(e);
    problem.value = error.code === 'invalidRequest' ? error.detail : 'Couldn’t reach the kept replies. Try again.';
  } finally {
    busy.value = false;
  }
}
const list = async (current: () => boolean) => {
  const found = (await call('apiStudio', { ask: { act: 'keptAnswers' } })) as ApiAnswerRow[];
  if (current()) rows.value = found;
};
function review() {
  message.value = problem.value = '';
  if (!session) return;
  const { project, request, active } = session;
  preview.value = keptReply(
    props.reply,
    {
      project: project.value.name,
      request: request.value.name,
      environment: active.value.name,
      method: request.value.method,
    },
    props.ignored ?? [],
    props.secrets,
  );
  if (!preview.value) problem.value = 'This reply can’t be checked for secrets, so it can’t be kept.';
}
const keep = () =>
  step(async (current) => {
    const answer = preview.value;
    if (!answer) return;
    await call('apiStudio', { ask: { act: 'keepAnswer', answer, secrets: [...props.secrets] } });
    preview.value = undefined;
    if (!current()) return;
    message.value = 'Kept the reply on this computer. Clear history deletes it.';
    await list(current);
  });
const show = () => (rows.value ? (rows.value = shown.value = undefined) : step(list));
const read = async (id: string) => (await call('apiStudio', { ask: { act: 'keptAnswer', id } })) as ApiAnswer;
const view = (id: string) =>
  shown.value?.id === id
    ? (shown.value = undefined)
    : step(async (current) => {
        const answer = await read(id);
        if (current()) shown.value = { id, answer };
      });
const use = (id: string) =>
  step(async (current) => {
    const answer = await read(id);
    if (current()) emit('use', answer);
  });
const drop = (id: string) =>
  step(async (current) => {
    await call('apiStudio', { ask: { act: 'dropAnswer', id } });
    if (shown.value?.id === id) shown.value = undefined;
    await list(current);
  });
</script>
<template>
  <section aria-label="Kept replies" class="kept">
    <strong>Kept replies</strong>
    <template v-if="preview">
      <p class="hint">
        This is what will be kept, with status {{ preview.status }} and {{ preview.headers.length }}
        {{ preview.headers.length === 1 ? 'header' : 'headers' }}. Check it for private details.
      </p>
      <pre tabindex="0" aria-label="Reply to keep">{{ preview.body }}</pre>
      <div class="line">
        <button type="button" class="btn" @click="preview = undefined">Cancel</button>
        <button type="button" class="btn primary" :disabled="busy" @click="keep">Keep reply</button>
      </div>
    </template>
    <div v-else class="line">
      <button v-if="session && complete" type="button" class="btn" :disabled="busy" @click="review">
        Keep reply on this computer
      </button>
      <span v-else class="hint">Only a complete text reply up to 2 MiB can be kept.</span>
      <button type="button" class="btn quiet" :aria-expanded="!!rows" :disabled="busy" @click="show">
        {{ rows ? 'Hide kept replies' : 'Show kept replies' }}
      </button>
    </div>
    <p v-if="problem" role="alert" class="problem">{{ problem }}</p>
    <p v-else-if="message" role="status" class="hint">{{ message }}</p>
    <p v-if="rows && !rows.length" class="hint">No replies are kept.</p>
    <div v-for="(row, i) in rows" :key="row.id" class="reply">
      <div class="line">
        <span class="grow"
          ><strong>{{ row.request || 'Request' }}</strong> · {{ row.method }} {{ row.status }} · {{ row.environment }} ·
          {{ row.project }} · {{ bytes(row.bytes) }} · {{ when.format(row.at) }}</span
        >
        <button type="button" class="btn quiet" :aria-label="'View reply ' + (i + 1)" :disabled="busy" @click="view(row.id)">
          {{ shown?.id === row.id ? 'Close' : 'View' }}
        </button>
        <button
          type="button"
          class="btn quiet"
          :aria-label="'Compare with reply ' + (i + 1)"
          title="Use this reply as the expected answer"
          :disabled="busy"
          @click="use(row.id)"
        >
          Compare
        </button>
        <button type="button" class="btn quiet" :aria-label="'Delete reply ' + (i + 1)" :disabled="busy" @click="drop(row.id)">
          Delete
        </button>
      </div>
      <template v-if="shown?.id === row.id">
        <div v-for="([name, value], n) in shown.answer.headers" :key="n" class="hint">{{ name }}: {{ value }}</div>
        <pre tabindex="0" aria-label="Kept reply">{{ shown.answer.body }}</pre>
      </template>
    </div>
  </section>
</template>
<style scoped>
.kept {
  display: grid;
  gap: 8px;
  margin-top: 16px;
  padding-top: 12px;
  border-top: 1px solid var(--line);
}
.reply {
  padding-bottom: 8px;
  border-bottom: 1px solid var(--line);
  overflow-wrap: anywhere;
}
pre {
  max-height: 32vh;
  margin: 0;
  overflow: auto;
  font: 13px/1.6 var(--mono);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
</style>
