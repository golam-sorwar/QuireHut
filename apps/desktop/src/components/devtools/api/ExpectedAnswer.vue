<script lang="ts">
import type { ApiAnswer } from '@/bindings/ApiAnswer';
import type { ApiEnvironment } from '@/bindings/ApiEnvironment';
import type { ApiRequest } from '@/bindings/ApiRequest';

type Expected = {
  status: number;
  body: string;
  ignored: Set<string>;
  /** Set for a kept reply. It must go when the kept replies are deleted. */
  kept?: number;
};
// Switching requests remounts the answer. Neither the file nor a request's position identifies this session.
const answers = new WeakMap<ApiEnvironment, WeakMap<ApiRequest, Expected>>();
</script>
<script setup lang="ts">
import { computed, ref, shallowReactive, watch } from 'vue';
import { compactJson, type JsonDiffEntry } from '@/lib/exact_json';
import { defaults, parse } from '@/lib/studio/document';
import { compare } from '@/lib/studio/transform';
import { publicCheck, readReply, type Reply } from './checks';
import { coverNode } from './cover';
import KeptAnswers from './KeptAnswers.vue';
import { deletions } from './kept';
import { fieldPath } from './path';

const props = defineProps<{
  environment: ApiEnvironment;
  request: ApiRequest;
  status: number;
  /** The answer as it came, for a person who wants to keep it. */
  reply?: Reply;
  doc: ReturnType<typeof readReply>;
  secrets: readonly string[];
}>();
const store = computed(() => {
  let map = answers.get(props.environment);
  if (!map) answers.set(props.environment, (map = shallowReactive(new WeakMap<ApiRequest, Expected>())));
  return map;
});
const saved = computed(() => {
  const found = store.value.get(props.request);
  return found?.kept === undefined || found.kept === deletions.value ? found : undefined;
});
const reviewing = ref(false);
watch(
  () => [props.environment, props.request, props.status, props.doc, props.secrets],
  () => (reviewing.value = false),
);
function comparable(doc: ReturnType<typeof readReply>) {
  if (!doc || doc.repeated.length) return;
  try {
    const body = compactJson(coverNode(doc.root, props.secrets));
    // Covering names can make distinct fields identical, and a mask can be longer than the original.
    if (!parse(body).repeated.length) return body;
  } catch {
    return;
  }
}
const current = computed(() => comparable(props.doc));
const refused = ref(false);
function use({ status, body, ignored }: ApiAnswer) {
  const text = comparable(readReply({ status, body, bytes: body.length, elapsed: 0, headers: [] }));
  refused.value = text === undefined;
  if (text === undefined) return;
  store.value.set(props.request, { status, body: text, ignored: shallowReactive(new Set(ignored)), kept: deletions.value });
  reviewing.value = false;
}
function save() {
  if (!reviewing.value || !current.value) return;
  store.value.set(props.request, { status: props.status, body: current.value, ignored: shallowReactive(new Set<string>()) });
  reviewing.value = false;
}
const changes = computed(() => {
  if (!saved.value || !current.value) return;
  try {
    // New credentials may have become known since the review. Cover the expected side again before showing differences.
    const before = compactJson(coverNode(parse(saved.value.body).root, props.secrets));
    return compare(before, current.value, defaults).diffs;
  } catch {
    return;
  }
});
const most = 100;
const visible = computed(() => {
  if (!changes.value) return;
  const paths = new Set(saved.value?.ignored);
  const ignored = new Map<string, JsonDiffEntry>();
  const rows: JsonDiffEntry[] = [];
  // A selected path may no longer differ, or may come after the last visible row.
  for (const change of changes.value) {
    if (paths.has(change.path)) ignored.set(change.path, change);
    else if (rows.length < most) rows.push(change);
  }
  return {
    count: changes.value.length - ignored.size,
    skipped: ignored.size,
    ignored: [...paths].map((path) => ({ path, name: field(path), change: ignored.get(path) })),
    rows: rows.map((change) => ({ ...change, name: field(change.path) })),
  };
});
// Compare returns JSON Pointers. Keep these exact, including array positions, even for names containing dots or slashes.
function field(path: string) {
  if (!path) return 'Whole answer';
  const parts = path
    .split('/')
    .slice(1)
    .map((part) => part.replaceAll('~1', '/').replaceAll('~0', '~'));
  const name = fieldPath(parts);
  return publicCheck(name, '', props.secrets) ? name : '';
}
const brief = (value = 'Missing') => (value.length > 600 ? value.slice(0, 600) + '…' : value);
</script>
<template>
  <section aria-label="Expected answer">
    <p class="hint">
      Keep the status and covered JSON for this request and environment until you close the project. Nothing is sent, and only a
      reply that you keep below is written to a file.
    </p>
    <p v-if="!current" class="problem" role="status">
      Use a complete JSON answer up to 2 MiB with unique field names before and after covering secrets.
    </p>
    <template v-if="reviewing && current">
      <strong>Preview · Status {{ status }}</strong>
      <pre tabindex="0" aria-label="Covered answer">{{ current }}</pre>
      <p class="hint">
        Check for private details. Covered values cannot be compared.<template v-if="saved">
          Replacing the answer clears ignored fields.</template
        >
      </p>
      <div class="line">
        <button type="button" class="btn" @click="reviewing = false">Cancel</button>
        <button type="button" class="btn primary" @click="save">
          {{ saved ? 'Replace expected answer' : 'Save expected answer' }}
        </button>
      </div>
    </template>
    <template v-else>
      <div class="line">
        <button v-if="current" type="button" class="btn" @click="reviewing = true">
          {{ saved ? 'Preview replacement' : 'Preview expected answer' }}
        </button>
        <button v-if="saved" type="button" class="btn quiet" @click="store.delete(request)">Forget expected answer</button>
      </div>
      <template v-if="saved && current">
        <p v-if="!visible" role="status" class="problem">
          Could not compare these answers. Check for repeated names or very long paths.
        </p>
        <template v-else>
          <p class="hint">Covered values are not checked. Ignore skips only the selected path, including its list position.</p>
          <p role="status">
            <strong v-if="saved.status !== status">Status {{ saved.status }} → {{ status }} · </strong>
            <template v-if="visible.count">{{ visible.count }} field {{ visible.count === 1 ? 'change' : 'changes' }}</template>
            <template v-else-if="saved.status === status">No differences in the checked values.</template>
            <template v-else>No other differences.</template>
            <template v-if="visible.count > most"> · Showing the first {{ most }}</template>
            <template v-if="saved.ignored.size"> · {{ visible.skipped }} ignored in this answer</template>
          </p>
          <details v-if="saved.ignored.size" open aria-label="Ignored fields">
            <summary>Ignored fields ({{ saved.ignored.size }})</summary>
            <div v-for="{ path, name, change } in visible.ignored" :key="path" class="ignored">
              <div class="line">
                <strong>{{ name || 'Covered field' }}</strong> · {{ change?.kind ?? 'Not applied to this answer' }}
                <button
                  type="button"
                  class="btn quiet"
                  :aria-label="'Restore ' + (name || 'covered field')"
                  @click="saved.ignored.delete(path)"
                >
                  Restore
                </button>
              </div>
              <template v-if="change">
                <div>Expected: {{ brief(change.left) }}</div>
                <div>Now: {{ brief(change.right) }}</div>
              </template>
            </div>
          </details>
          <p v-if="saved.ignored.size >= most" class="hint">Restore a field before ignoring another.</p>
          <strong v-if="saved.ignored.size && visible.count">Changes still checked</strong>
          <div v-for="change of visible.rows" :key="change.path" class="change">
            <div class="line">
              <strong>{{ change.name || 'Covered field' }}</strong> · {{ change.kind }}
              <button
                v-if="change.path && change.name && saved.ignored.size < most"
                type="button"
                class="btn quiet"
                :aria-label="'Ignore ' + change.name"
                @click="saved.ignored.add(change.path)"
              >
                Ignore
              </button>
            </div>
            <div>Expected: {{ brief(change.left) }}</div>
            <div>Now: {{ brief(change.right) }}</div>
          </div>
        </template>
      </template>
    </template>
    <p v-if="refused" role="alert" class="problem">Only a kept JSON reply with unique field names can be compared.</p>
    <KeptAnswers v-if="reply" :reply="reply" :ignored="saved?.ignored" :secrets="secrets" @use="use" />
  </section>
</template>
<style scoped>
details {
  margin-bottom: var(--gap-2);
  padding: var(--gap-2);
  background: var(--sunken);
  border-radius: var(--r-s);
}
summary {
  cursor: pointer;
  font-weight: 600;
}
pre,
.ignored,
.change {
  font: 13px/1.6 var(--mono);
  overflow-wrap: anywhere;
  padding: 8px 0;
  border-bottom: 1px solid var(--line);
}
pre {
  max-height: 32vh;
  overflow: auto;
  white-space: pre-wrap;
}
</style>
