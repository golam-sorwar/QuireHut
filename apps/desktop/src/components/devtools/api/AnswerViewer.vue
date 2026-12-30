<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { ApiStudioAsk } from '@/bindings/ApiStudioAsk';
import { call } from '@/lib/bridge';
import OriginalReview from './OriginalReview.vue';

interface Part {
  body: string;
  binary?: boolean;
  more?: boolean;
  next?: number;
  offset?: number;
}
interface Reply extends Part {
  id?: string;
  mime?: string;
  bytes?: number;
}
interface Cookie {
  name: string;
  origin: string;
  path: string;
  secure: boolean;
  httpOnly: boolean;
}
interface Preview {
  pages: number;
  dataUrl: string;
}
const props = defineProps<{ response: Reply; environment: string; tab: 'Body' | 'Cookies' }>();
const part = shallowRef<Part>(props.response),
  preview = shallowRef<Preview>(),
  page = ref(0);
const previous = ref<number[]>([]),
  cookies = shallowRef<Cookie[]>([]);
const pending = ref(false),
  failure = ref(''),
  status = ref('');
const picture = computed(() => props.response.mime === 'application/pdf' || props.response.mime?.startsWith('image/'));
const suffix: Record<string, string> = {
  'application/pdf': 'pdf',
  'image/png': 'png',
  'image/gif': 'gif',
  'image/webp': 'webp',
  'image/jpeg': 'jpg',
  'application/json': 'json',
  'application/xml': 'xml',
  'text/xml': 'xml',
  'text/plain': 'txt',
};
const ask = <T,>(ask: ApiStudioAsk) => call('apiStudio', { ask }) as Promise<T>;
let generation = 0;
onBeforeUnmount(() => generation++);
async function load<T>(read: () => Promise<T>, apply: (result: T) => void, message: string) {
  const current = ++generation;
  pending.value = true;
  failure.value = '';
  status.value = '';
  try {
    const result = await read();
    if (generation === current) apply(result);
  } catch {
    if (generation === current) failure.value = message;
  } finally {
    if (generation === current) pending.value = false;
  }
}
function show(index: number) {
  const id = props.response.id;
  if (!id) return;
  return load(
    () => ask<Preview>({ act: 'preview', id, page: index }),
    (result) => {
      if (!result.dataUrl.startsWith('data:image/png;base64,')) throw new Error();
      preview.value = result;
      page.value = index;
    },
    'Couldn’t preview this answer. Download it to open it in another app.',
  );
}
function move(back: boolean) {
  const id = props.response.id,
    offset = back ? previous.value.at(-1) : part.value.next;
  if (!id || offset === undefined) return;
  return load(
    () => (offset === 0 ? Promise.resolve(props.response) : ask<Part>({ act: 'answer', id, offset, limit: 65536 })),
    (result) => {
      if (back) previous.value.pop();
      else previous.value.push(part.value.offset ?? 0);
      part.value = { ...result, offset };
    },
    'Couldn’t read this part. Download the answer or send the request again.',
  );
}
function list(remove?: Cookie) {
  const environment = props.environment;
  return load(
    async () => {
      if (remove) await ask({ act: 'deleteCookie', environment, origin: remove.origin, path: remove.path, name: remove.name });
      return ask<Cookie[]>({ act: 'cookies', environment });
    },
    (result) => (cookies.value = result),
    'Couldn’t update cookies. Reopen this environment and try again.',
  );
}
const review = ref(false);
function download() {
  review.value = false;
  const { id, mime, binary } = props.response;
  if (!id) return;
  const suffixName = suffix[mime ?? ''] ?? (binary ? 'bin' : 'txt');
  return load(
    async () => {
      const grant = await call('pickSave', { name: 'answer.' + suffixName });
      if (!grant) return '';
      await ask({ act: 'download', id, grant: grant.grant });
      return 'Answer saved.';
    },
    (result) => (status.value = result),
    'Couldn’t save the answer. Choose a new name in a writable folder.',
  );
}
watch(
  () => [props.response, props.environment, props.tab],
  () => {
    review.value = false;
    generation++;
    pending.value = false;
    failure.value = '';
    status.value = '';
    part.value = props.response;
    previous.value = [];
    preview.value = undefined;
    page.value = 0;
    cookies.value = [];
    if (props.tab === 'Cookies') void list();
    else if (picture.value) void show(0);
  },
  { immediate: true },
);
</script>
<template>
  <div class="viewer" :aria-busy="pending">
    <template v-if="tab === 'Cookies'">
      <p class="hint">Cookies stay in this session. Values are hidden.</p>
      <p v-if="!cookies.length && !pending && !failure" role="status">No cookies in this environment.</p>
      <div v-for="(item, index) in cookies" :key="index" class="cookie">
        <div>
          <strong>{{ item.name }}</strong> {{ item.secure ? 'Secure' : '' }} {{ item.httpOnly ? 'HttpOnly' : '' }}<br /><span
            class="hint selectable"
            >{{ item.origin }}{{ item.path }}</span
          >
        </div>
        <button
          type="button"
          class="btn quiet"
          :disabled="pending"
          :aria-label="'Delete cookie ' + item.name"
          @click="list(item)"
        >
          Delete
        </button>
      </div>
    </template>
    <template v-else>
      <div class="controls">
        <template v-if="preview && preview.pages > 1">
          <button class="btn" type="button" aria-label="Previous page" :disabled="pending || !page" @click="show(page - 1)">
            Previous
          </button>
          <span role="status">Page {{ page + 1 }} of {{ preview.pages }}</span>
          <button
            class="btn"
            type="button"
            aria-label="Next page"
            :disabled="pending || page + 1 >= preview.pages"
            @click="show(page + 1)"
          >
            Next
          </button>
        </template>
        <template v-else-if="!picture && response.more">
          <button
            type="button"
            class="btn"
            aria-label="Previous part"
            :disabled="pending || !previous.length"
            @click="move(true)"
          >
            Previous
          </button>
          <span role="status">Part {{ previous.length + 1 }}</span>
          <button type="button" class="btn" aria-label="Next part" :disabled="pending || !part.more" @click="move(false)">
            Next
          </button>
        </template>
        <button v-if="response.id" type="button" class="btn download" :disabled="pending" @click="review = true">
          Download original
        </button>
        <OriginalReview v-if="review" action="Download" @close="review = false" @accept="download" />
      </div>
      <img
        v-if="preview"
        :src="preview.dataUrl"
        :alt="response.mime === 'application/pdf' ? 'PDF page ' + (page + 1) : 'Answer picture'"
      />
      <template v-else-if="!picture">
        <span v-if="part.binary" class="hint">Binary answer · Base64</span>
        <pre class="scroll selectable" :key="part.offset" tabindex="0" aria-label="Response body">{{
          part.body || 'Empty response'
        }}</pre>
      </template>
    </template>
    <span v-if="failure" role="alert">{{ failure }}</span>
    <span v-if="status" role="status">{{ status }}</span>
  </div>
</template>
<style scoped>
.viewer {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 8px;
  font-size: 13px;
  overflow-wrap: anywhere;
}
.controls,
.cookie {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.cookie > div {
  flex: 1;
  min-width: 0;
}
.cookie {
  padding: 8px 0;
  border-bottom: 1px solid var(--line);
}
.download {
  margin-inline-start: auto;
}
img {
  max-width: 100%;
  margin-inline: auto;
}
pre {
  margin: 0;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  max-height: 54vh;
  font: 13px/1.6 var(--mono);
}
</style>
