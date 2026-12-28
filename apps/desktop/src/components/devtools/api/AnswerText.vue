<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
/** The text of an answer, with colours when it is JSON, and a search that marks the places it finds. */
const props = defineProps<{ text: string; json?: boolean; wrap?: boolean }>();
const finding = defineModel<boolean>('finding', { required: true });
const parts = computed(() => {
  const s = props.text;
  if (!props.json || s.length > 48000) return [{ text: s || 'Empty response', tone: '' }];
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
const lines = computed(() =>
  !props.wrap && props.text.length <= 80000
    ? props.text
        .split('\n')
        .map((_, i) => i + 1)
        .join('\n')
    : '',
);

const body = useTemplateRef<HTMLElement>('body'),
  input = useTemplateRef<HTMLInputElement>('input');
const query = ref(''),
  at = ref(0);
const most = 1000;
const places = computed(() => {
  const found: { from: number; length: number }[] = [];
  if (!finding.value || !query.value) return found;
  // Not by lower case, because some letters get longer in it and every place after them would shift.
  const q = new RegExp(query.value.replace(/[\\^$.*+?()[\]{}|/]/g, '\\$&'), 'giu');
  for (let hit = q.exec(props.text); hit && found.length < most; hit = q.exec(props.text))
    found.push({ from: hit.index, length: hit[0].length });
  return found;
});
function range(from: number, length: number) {
  const walk = document.createTreeWalker(body.value!, NodeFilter.SHOW_TEXT);
  const spot = document.createRange();
  let passed = 0,
    begun = false;
  for (let node = walk.nextNode(); node; node = walk.nextNode()) {
    const size = node.textContent!.length;
    if (!begun && from < passed + size) {
      spot.setStart(node, from - passed);
      begun = true;
    }
    if (begun && from + length <= passed + size) {
      spot.setEnd(node, from + length - passed);
      return spot;
    }
    passed += size;
  }
}
const marks = () => (typeof CSS === 'undefined' ? undefined : CSS.highlights);
async function mark() {
  await nextTick();
  marks()?.delete('answer-found');
  const place = places.value[at.value];
  const spot = body.value && place ? range(place.from, place.length) : undefined;
  if (!spot) return;
  if (marks()) marks()!.set('answer-found', new Highlight(spot));
  else {
    const chosen = getSelection();
    chosen?.removeAllRanges();
    chosen?.addRange(spot);
  }
  const pane = body.value!.closest<HTMLElement>('.scroll');
  if (!pane) return;
  const box = spot.getBoundingClientRect(),
    room = pane.getBoundingClientRect();
  if (box.top < room.top + 48 || box.bottom > room.bottom) pane.scrollTop += box.top - room.top - room.height / 2;
  if (box.left < room.left || box.right > room.right) pane.scrollLeft += box.left - room.left - room.width / 2;
}
watch(query, () => (at.value = 0));
watch([places, at], mark);
watch(
  finding,
  (on) => {
    if (on) void nextTick(() => input.value?.focus());
    else marks()?.delete('answer-found');
  },
  { immediate: true },
);
onBeforeUnmount(() => marks()?.delete('answer-found'));
function step(by: number) {
  const n = places.value.length;
  if (n) at.value = (at.value + by + n) % n;
}
</script>
<template>
  <div v-if="finding" class="find">
    <input
      ref="input"
      v-model="query"
      class="input"
      type="search"
      aria-label="Find in response"
      placeholder="Find in response"
      @keydown.enter.prevent="step($event.shiftKey ? -1 : 1)"
      @keydown.esc.stop.prevent="finding = false"
    />
    <span class="hint" role="status">{{
      places.length ? at + 1 + ' of ' + places.length + (places.length === most ? '+' : '') : query ? 'Not found' : ''
    }}</span>
    <button
      type="button"
      class="btn quiet"
      title="Previous"
      aria-label="Previous match"
      :disabled="!places.length"
      @click="step(-1)"
    >
      <AppIcon name="up" :size="16" />
    </button>
    <button type="button" class="btn quiet" title="Next" aria-label="Next match" :disabled="!places.length" @click="step(1)">
      <AppIcon name="down" :size="16" />
    </button>
  </div>
  <div class="code" :class="{ wrap }">
    <pre v-if="lines" aria-hidden="true" class="numbers">{{ lines }}</pre>
    <pre
      ref="body"
      aria-label="Response body"
    ><span v-for="(part,i) in parts" :key="i" :class="part.tone">{{part.text}}</span></pre>
  </div>
</template>
<style scoped>
.find {
  position: sticky;
  z-index: 1;
  top: -10px;
  left: 0;
  display: flex;
  align-items: center;
  gap: 8px;
  margin: -10px -12px 8px;
  padding: 6px 12px;
  background: var(--panel);
  border-bottom: 1px solid var(--line);
}
.input {
  flex: 1;
  min-width: 0;
  max-width: 320px;
  height: 32px;
}
.btn {
  min-height: 32px;
  padding: 0 7px;
}
.code {
  display: flex;
  gap: 16px;
  min-width: max-content;
}
.code.wrap {
  min-width: 0;
}
pre {
  margin: 0;
  color: var(--ink);
  font: 13px/1.65 var(--mono);
  white-space: pre;
}
.wrap pre {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
.numbers {
  padding-right: 10px;
  color: var(--muted);
  border-right: 1px solid var(--line);
  text-align: right;
  user-select: none;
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
</style>
<style>
::highlight(answer-found) {
  color: #1c1500;
  background: #ffd54a;
}
</style>
