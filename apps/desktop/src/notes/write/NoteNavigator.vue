<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { Desk } from '@/lib/markdown/desk';
import { expression } from '@/lib/markdown/find';
import { parse } from '@/lib/markdown/inline';
import { hunks } from '@/lib/markdown/diff';
import { change, type Span } from '@/lib/markdown/text';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import DiffList from '@/markdown/DiffList.vue';
import { Fence } from '../code';
import { front } from './shapes';

const props = defineProps<{ desk: Desk; mode: 'find' | 'outline' }>();
const emit = defineEmits<{ close: [] }>();
const d = props.desk;
function go(range: Span) {
  d.extras.value = [];
  d.pause();
  d.selection.value = range;
  emit('close');
}

const folded = ref(new Set<number>());
const limit = ref(100);
const headings = computed(() => {
  const list = d.headings.value;
  let hidden = 7;
  return list.flatMap((h, i) => {
    if (h.level > hidden) return [];
    const children = (list[i + 1]?.level ?? 0) > h.level;
    const closed = children && folded.value.has(h.start);
    hidden = closed ? h.level : 7;
    return [{ ...h, children, closed }];
  });
});
function jump(start: number) {
  const at = d.ahead(start, false);
  go({ start: at, end: at });
}

const selection = d.selection.value;
const selected = selection.end - selection.start <= 512 ? d.lines.slice(selection.start, selection.end) : '';
const query = ref(/[\r\n]/.test(selected) ? '' : selected),
  instead = ref(''),
  matchCase = ref(false),
  whole = ref(false);
const at = ref(0),
  preview = ref(false),
  chosen = ref<boolean[]>([]);
// Only offer changes we can show in full. Never split a formatted run or edit a picture, address or code sample.
const most = 500;
const matches = computed(() => {
  void d.version.value;
  const hits: Span[] = [];
  if (!query.value) return hits;
  const re = expression({ find: query.value, pattern: false, matchCase: matchCase.value, word: whole.value });
  const fence = new Fence();
  for (let i = front(d.lines) + 1; i < d.lines.count; i++) {
    const line = d.lines.text[i]!;
    if (fence.code(line) || line.length > 20_000) continue;
    re.lastIndex = 0;
    if (!re.test(line)) continue;
    re.lastIndex = 0;
    for (const leaf of parse(line)) {
      if (leaf.kind !== 'text' || leaf.address || leaf.marks.some((m) => m.look === 'code')) continue;
      for (const m of leaf.src.matchAll(re)) {
        const start = d.lines.start(i) + leaf.at + m.index;
        hits.push({ start, end: start + m[0].length });
        if (hits.length > most) return hits;
      }
    }
  }
  return hits;
});
watch(
  matches,
  (list) => {
    at.value = Math.max(
      0,
      list.findIndex((h) => h.start >= selection.start),
    );
    preview.value = false;
  },
  { immediate: true },
);
const hit = computed(() => matches.value[at.value]);
function step(by: number) {
  const n = matches.value.length;
  if (n) at.value = (at.value + by + n) % n;
}
const single = ref(false);
const edits = computed(() => {
  const ranges = single.value && hit.value ? [hit.value] : matches.value;
  return ranges.map((range) => ({ range, text: instead.value }));
});
const changes = computed(() => hunks(d.lines, edits.value));
function review(one: boolean) {
  single.value = one;
  chosen.value = changes.value.map(() => true);
  preview.value = true;
}
const used = computed(() => changes.value.flatMap((part, i) => (chosen.value[i] ? part.edits.map((k) => edits.value[k]!) : [])));
const tooLong = computed(() => {
  const bytes = new TextEncoder();
  const added = bytes.encode(instead.value).length;
  return (
    bytes.encode(d.lines.all()).length +
      used.value.reduce((n, { range }) => n + added - bytes.encode(d.lines.slice(range.start, range.end)).length, 0) >
    2 << 20
  );
});
function apply() {
  const first = used.value[0];
  if (!preview.value || !first || tooLong.value || d.locked) return;
  d.extras.value = [];
  if (d.edit(change(used.value, first.range.start + first.text.length))) emit('close');
}
</script>
<template>
  <ModalDialog v-if="mode === 'outline'" title="Note outline" @close="emit('close')">
    <nav class="scroll" aria-label="Note headings">
      <p v-if="!headings.length" class="muted">Add a heading to see it here.</p>
      <div v-for="h in headings.slice(0, limit)" :key="h.start" class="row" :style="{ paddingLeft: (h.level - 1) * 16 + 'px' }">
        <button
          v-if="h.children"
          type="button"
          class="icon-btn"
          :aria-expanded="!h.closed"
          :aria-label="(h.closed ? 'Expand ' : 'Collapse ') + h.words"
          @click="h.closed ? folded.delete(h.start) : folded.add(h.start)"
        >
          <AppIcon :name="h.closed ? 'chevron' : 'chevron-down'" :size="16" />
        </button>
        <button type="button" class="btn quiet grow heading" @click="jump(h.start)">{{ h.words || 'Untitled heading' }}</button>
      </div>
      <button type="button" v-if="headings.length > limit" class="btn" @click="limit += 100">More headings</button>
    </nav>
    <div class="actions"><button class="btn" type="button" @click="emit('close')">Close</button></div>
  </ModalDialog>
  <ModalDialog
    v-else
    :key="preview ? 'preview' : 'find'"
    title="Find and replace in note"
    :wide="preview"
    @close="preview ? (preview = false) : emit('close')"
  >
    <template v-if="preview">
      <DiffList v-model:chosen="chosen" :hunks="changes" />
      <p v-if="tooLong" role="alert">This would make the note larger than 2 MiB. Choose fewer lines.</p>
      <div class="actions">
        <button type="button" class="btn" @click="preview = false">Back</button>
        <button type="button" class="btn primary" :disabled="!used.length || tooLong || d.locked" @click="apply">
          Replace {{ used.length }}
        </button>
      </div>
    </template>
    <div class="stack" v-else>
      <div class="row">
        <input
          autofocus
          class="input grow"
          aria-label="Find in note"
          placeholder="Find in note"
          maxlength="512"
          v-model="query"
          @keydown.enter.prevent="step($event.shiftKey ? -1 : 1)"
        />
        <button
          v-for="by in [-1, 1]"
          :key="by"
          type="button"
          class="icon-btn"
          :aria-label="by < 0 ? 'Previous match' : 'Next match'"
          :disabled="!hit"
          @click="step(by)"
        >
          <AppIcon :name="by < 0 ? 'up' : 'down'" :size="16" />
        </button>
      </div>
      <div class="row">
        <label><input type="checkbox" v-model="matchCase" /> Match case</label>
        <label><input type="checkbox" v-model="whole" /> Whole words</label>
      </div>
      <p class="muted">
        Searches text within the same formatting. Skips code, pictures, addresses and lines over 20,000 characters.
      </p>
      <p role="status" v-if="query">
        {{
          matches.length > most
            ? 'More than 500 matches. Narrow your search.'
            : hit
              ? `${at + 1} of ${matches.length} · Line ${d.lines.line(hit.start) + 1}`
              : 'No matches'
        }}
      </p>
      <p v-if="hit" class="sample">
        {{ d.lines.slice(Math.max(0, hit.start - 40), hit.start) }}<mark>{{ d.lines.slice(hit.start, hit.end) }}</mark
        >{{ d.lines.slice(hit.end, hit.end + 40) }}
      </p>
      <input class="input" aria-label="Replace with" placeholder="Replace with" maxlength="1000" v-model="instead" />
      <div class="actions">
        <button class="btn" type="button" @click="emit('close')">Close</button>
        <button class="btn" type="button" :disabled="!hit" @click="hit && go(hit)">Go to match</button>
        <button v-if="matches.length > 1" class="btn" type="button" :disabled="!hit || d.locked" @click="review(true)">
          Preview one
        </button>
        <button class="btn primary" type="button" :disabled="!hit || matches.length > most || d.locked" @click="review(false)">
          Preview replacements
        </button>
      </div>
    </div>
  </ModalDialog>
</template>
<style scoped>
nav {
  max-height: 56vh;
}
.heading {
  text-align: left;
  justify-content: flex-start;
  white-space: normal;
  overflow-wrap: anywhere;
  height: auto;
}
.stack {
  gap: 12px;
}
.actions,
.row {
  flex-wrap: wrap;
}
.sample {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  max-height: 16vh;
  overflow: auto;
}
</style>
