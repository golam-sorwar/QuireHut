<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { settings } from '@/lib/store';
import type { WordEditor } from './editor';
import { contexts, findText, pageSize } from './find';
import { sectionAt } from './paper';
import { recounted, recount } from './numbering';
import { replaceMatches, wholeDocument } from './review';

const props = defineProps<{ editor: WordEditor; inEdge?: boolean }>();
const emit = defineEmits<{ close: [] }>();
const { blocks, index, ready, message, mode, change, focus, span, current, draft, selected, loaded } = props.editor;
const query = ref(''),
  replacement = ref(''),
  scope = ref('document'),
  matchCase = ref(true),
  whole = ref(false);
const outline = computed(() => {
  let section = 0;
  return blocks.value.flatMap((block, i) => {
    const first = !i || !!blocks.value[i - 1]?.ends;
    if (first) section++;
    return first || block.heading ? [{ block, i, section: first ? section : undefined }] : [];
  });
});
/** Whether a bookmark, comment or field of the file goes over the place before this block. */
function tied(i: number) {
  const next = blocks.value.slice(i).find((b) => b.source !== undefined)?.source;
  return next !== undefined && !!loaded.value?.styles?.blocks?.[next]?.tied;
}
/** Stop at the next peer or parent. Neither the heading nor its neighbour can leave children behind. */
function swap(direction: -1 | 1) {
  const list = blocks.value,
    level = selected.value?.heading;
  if (!level || !ready.value || props.inEdge || draft.value.trim() || mode.value !== 'edit') return;
  const boundary = (start: number, step: number) => {
    let i = start + step;
    while (list[i] && (list[i]!.heading ?? Infinity) > level) i += step;
    return i;
  };
  const neighbour = boundary(index.value, direction);
  if (list[neighbour]?.heading !== level) return;
  const start = Math.min(neighbour, index.value),
    middle = Math.max(neighbour, index.value),
    end = boundary(middle, 1);
  // Tables, pictures and protected objects go along as they are. The end of a section holds the pages before it, and an
  // open suggestion or a new comment is decided where it stands.
  if (list.slice(start, end).some((b) => b.ends || b.before !== undefined || b.comment)) return;
  if (tied(start) || tied(middle) || tied(end)) return;
  return { start, middle, end };
}
const up = computed(() => swap(-1)),
  down = computed(() => swap(1));
function move(plan: ReturnType<typeof swap>) {
  if (!plan) return;
  const { start, middle, end } = plan,
    list = blocks.value;
  const next = [...list.slice(0, start), ...list.slice(middle, end), ...list.slice(start, middle), ...list.slice(end)];
  const displaced = start + end - middle;
  if (!start) {
    // change() puts the page settings on the new first block. Do not leave a second copy behind.
    const old = { ...next[displaced]! };
    for (const key of wholeDocument) delete old[key];
    next[displaced] = old;
  }
  const counted = recount(next);
  change(counted.blocks);
  focus(index.value === start ? displaced : start, 0);
  message.value =
    'Moved the heading and its contents. Undo to move them back.' + (counted.captions || counted.sources ? ' ' + recounted : '');
}
const range = computed(() => {
  if (scope.value === 'selection') return current();
  if (scope.value !== 'section') return;
  let start = index.value,
    end = start;
  while (start && !blocks.value[start - 1]?.ends) start--;
  while (end < blocks.value.length - 1 && !blocks.value[end]?.ends) end++;
  return { start, end, from: 0, to: blocks.value[end]?.text.length ?? 0 };
});
const emptySelection = computed(
  () => scope.value === 'selection' && range.value?.start === range.value?.end && range.value?.from === range.value?.to,
);
const section = computed(() => 'Section ' + (sectionAt(blocks.value, index.value) + 1));
const found = computed(() => {
  const result = findText(blocks.value, query.value, replacement.value, matchCase.value, whole.value, range.value);
  const name = scope.value === 'section' ? section.value : scope.value === 'selection' ? 'Selection' : 'Document';
  const unchanged = result.count - result.changes - result.readOnly;
  const summary = [`${result.count} ${result.count === 1 ? 'match' : 'matches'}`];
  if (result.readOnly) summary.push(`${result.readOnly} read-only`);
  if (unchanged) summary.push(`${unchanged} already the same`);
  return { ...result, name, summary: summary.join(' · '), suggest: mode.value === 'suggest', author: settings.author };
});
const resultsPage = ref(0);
watch(found, () => (resultsPage.value = 0));
const hits = computed(() => contexts(found.value, 'hits', resultsPage.value));
const confirmation = shallowRef<typeof found.value>();
const page = ref(0);
const examples = computed(() => (confirmation.value ? contexts(confirmation.value, 'edits', page.value) : []));
function apply(one?: { i: number; at: number }) {
  const plan = confirmation.value;
  confirmation.value = undefined;
  if (!plan || !ready.value || plan !== found.value || plan.problem || !plan.changes) {
    message.value = 'Nothing changed. Check the preview again.';
    return;
  }
  const next = blocks.value.slice();
  for (const { block, i, edits } of plan.rows) {
    if (!edits.length || (one && i !== one.i)) continue;
    next[i] = replaceMatches(block, plan.query, plan.replacement, plan.suggest, plan.author, one ? [one.at] : edits);
  }
  change(next);
  span.value = undefined;
  const count = one ? 1 : plan.changes;
  message.value = `${plan.suggest ? 'Suggested' : 'Made'} ${count} ${count === 1 ? 'change' : 'changes'}. Undo to restore the text.`;
}
</script>
<template>
  <aside class="outline scroll" aria-label="Outline and search" @keydown.esc.stop.prevent="emit('close')">
    <h2>
      {{ query ? 'Find and replace' : 'Outline' }}
      <button class="btn quiet" aria-label="Close outline" @click="emit('close')">Close</button>
    </h2>
    <input v-model="query" type="search" class="input" placeholder="Find text" aria-label="Find text" />
    <template v-if="query">
      <select v-model="scope" class="select" aria-label="Search in">
        <option value="document">Document</option>
        <option value="section">{{ section }}</option>
        <option value="selection">Selection</option>
      </select>
      <label><input v-model="matchCase" type="checkbox" aria-label="Match case" />Match case</label>
      <label><input v-model="whole" type="checkbox" aria-label="Whole words" />Whole words</label>
      <input v-model="replacement" type="text" aria-label="Replace with" class="input" placeholder="Replace with" />
      <button
        class="btn preview"
        :disabled="!found.changes || !!found.problem || !ready"
        @click="
          page = 0;
          confirmation = found;
        "
      >
        Preview ({{ found.changes }})
      </button>
      <small role="status">{{ emptySelection ? 'Select text on the page first.' : found.problem || found.summary }}</small>
      <small
        >Body text only, except hidden paragraphs. Tables, protected text, words with footnotes or endnotes and matches across
        links are read-only.</small
      >
      <div v-if="found.count > pageSize" class="results">
        <button class="btn" :disabled="!resultsPage" @click="resultsPage--">Previous</button>
        <button class="btn" :disabled="(resultsPage + 1) * pageSize >= found.count" @click="resultsPage++">Next</button>
      </div>
      <button
        v-for="(hit, n) of hits"
        :key="hit.i + ':' + hit.at"
        class="entry result"
        :aria-current="index === hit.i && span?.from === hit.at && span.to === hit.at + query.length"
        @click="focus(hit.i, hit.at, hit.at + query.length)"
      >
        <small>{{ resultsPage * pageSize + n + 1 }} · Paragraph {{ hit.i + 1 }}</small>
        {{ hit.before }}<mark>{{ hit.text }}</mark
        >{{ hit.after }}
      </button>
    </template>
    <template v-else>
      <div class="results">
        <button class="btn" aria-label="Move section up" :disabled="!up" @click="move(up)">Move up</button>
        <button class="btn" aria-label="Move section down" :disabled="!down" @click="move(down)">Move down</button>
      </div>
      <small v-if="draft.trim()">Finish your comment first.</small>
      <small v-else-if="inEdge || mode !== 'edit'">Return to the body in Editing mode to move a section.</small>
      <small v-else-if="!selected?.heading">Choose a heading to move it with its contents.</small>
      <small v-else-if="!up && !down"
        >Moves need a heading at the same level. Section breaks, open suggestions, new comments and bookmarks across both parts
        stay in place.</small
      >
      <small v-else>Move this heading, with its text, tables and pictures, past a heading at the same level.</small>
      <button
        v-for="{ block, i, section: number } of outline"
        :key="i"
        class="entry clip"
        :aria-current="index === i"
        :style="{ paddingInlineStart: 8 + Math.min(5, (block.heading || 1) - 1) * 10 + 'px' }"
        @click="focus(i, 0)"
      >
        <small
          ><template v-if="number">Section {{ number }} </template
          ><template v-if="block.heading">Heading {{ block.heading }}</template></small
        >
        {{ (!block.hidden && block.text.slice(0, 80)) || 'Paragraph ' + (i + 1) }}
      </button>
    </template>
  </aside>
  <ModalDialog v-if="confirmation" title="Review replacements" @close="confirmation = undefined">
    <p>{{ confirmation.name }} · {{ confirmation.summary }} · {{ confirmation.suggest ? 'Suggesting' : 'Editing' }}</p>
    <small
      >{{ confirmation.matchCase ? 'Match case' : 'Ignore case' }} ·
      {{ confirmation.whole ? 'Whole words' : 'Any part of a word' }}</small
    >
    <p v-if="!confirmation.replacement">An empty replacement removes the matching text.</p>
    <div :key="page" class="examples scroll">
      <div v-for="(hit, n) of examples" :key="hit.i + ':' + hit.at">
        <small>{{ page * pageSize + n + 1 }} · Paragraph {{ hit.i + 1 }}</small>
        <p dir="auto">
          {{ hit.before }}<del>{{ hit.text }}</del
          ><ins>{{ confirmation.replacement }}</ins
          >{{ hit.after }}
        </p>
        <button class="btn quiet" :aria-label="'Replace this one: change ' + (page * pageSize + n + 1)" @click="apply(hit)">
          Replace this one
        </button>
      </div>
    </div>
    <div v-if="confirmation.changes > pageSize" class="actions">
      <button class="btn" :disabled="!page" @click="page--">Previous</button>
      <span role="status">{{ page + 1 }} / {{ Math.ceil(confirmation.changes / pageSize) }}</span>
      <button class="btn" :disabled="(page + 1) * pageSize >= confirmation.changes" @click="page++">Next</button>
    </div>
    <div class="actions">
      <button class="btn" autofocus @click="confirmation = undefined">Cancel</button>
      <button class="btn primary" @click="apply()">Replace all ({{ confirmation.changes }})</button>
    </div>
  </ModalDialog>
</template>
<style scoped>
.outline {
  flex: none;
  width: 244px;
  padding: 16px 12px;
  overflow: auto;
  border-right: 1px solid var(--line);
  background: color-mix(in srgb, var(--sunken) 25%, var(--panel));
}
h2 {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  font-size: 14px;
  padding: 4px 8px;
  border-radius: 7px;
  background: var(--sunken);
  margin: 0 0 8px;
}
small {
  font-size: 12px;
  color: var(--muted);
  display: block;
  margin: 4px 0;
}
.outline label {
  display: flex;
  align-items: center;
  gap: 4px;
  min-height: 28px;
}
.examples {
  max-height: 36vh;
  overflow: auto;
  overflow-wrap: anywhere;
}
.examples p {
  white-space: pre-wrap;
}
.results {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}
.result {
  overflow-wrap: anywhere;
  white-space: pre-wrap;
}
.result mark {
  color: var(--ink);
  background: var(--light);
  text-decoration: underline;
}
.examples del {
  color: var(--red);
}
.examples ins {
  color: var(--green);
}
.outline .select,
.outline .input {
  width: 100%;
  margin: 8px 0;
}
.entry {
  display: block;
  width: 100%;
  border-radius: 7px;
  color: var(--ink);
  text-align: left;
  background: none;
  border: 0;
  padding: 8px 12px;
  max-width: 100%;
  font-weight: 600;
}
.entry[aria-current='true'] {
  color: var(--blue);
  background: color-mix(in srgb, var(--blue) 12%, var(--panel));
}
@container (max-width:980px) {
  .outline {
    width: 208px;
    padding: 12px;
  }
}
@container (max-width:740px) {
  .outline {
    width: 100%;
    max-height: 27%;
    padding: 8px;
  }
}
</style>
