<script setup lang="ts">
import { computed, ref, nextTick, watch } from 'vue';
import type { Branch } from '@/lib/studio/document';
const props = defineProps<{
  id: string;
  label: string;
  text: string;
  wrap: boolean;
  rows?: Branch[];
  error?: string;
  readonly?: boolean;
  missingVariables?: string[];
}>();
const emit = defineEmits<{ change: [text: string]; scroll: [ratio: number]; cursor: [line: number, column: number] }>();
const input = ref<HTMLTextAreaElement>(),
  paint = ref<HTMLElement>(),
  gutter = ref<HTMLElement>();
const cursor = ref(0),
  line = ref(1),
  folds = ref<Branch[]>([]);
const doc = computed(() => props.text.replace(/\r\n?/g, '\n'));
// Native text fields collapse CRLF pairs. Keep editing and copying on original source offsets.
const rows = computed(() => {
  if (!props.text.includes('\r\n')) return props.rows;
  const offsets: number[] = [];
  for (const m of props.text.matchAll(/\r\n/g)) offsets.push(m.index);
  function offset(index: number) {
    let lo = 0,
      hi = offsets.length;
    while (lo < hi) {
      const middle = Math.floor((lo + hi) / 2);
      if (offsets[middle]! < index) lo = middle + 1;
      else hi = middle;
    }
    return index - lo;
  }
  return props.rows?.map((r) => ({ ...r, start: offset(r.start), end: offset(r.end) }));
});
// Several regions can be folded at once. Each folded one becomes a single mark in the shown text.
const layout = computed(() => {
  const list = [...folds.value].sort((a, b) => a.start - b.start);
  const runs: { d: number; s: number; len: number; folded?: boolean }[] = [];
  let out = '',
    at = 0;
  for (const f of list) {
    if (f.start > at) {
      runs.push({ d: out.length, s: at, len: f.start - at });
      out += doc.value.slice(at, f.start);
    }
    runs.push({ d: out.length, s: f.start, len: 1, folded: true });
    out += '…';
    at = f.end;
  }
  if (at < doc.value.length) {
    runs.push({ d: out.length, s: at, len: doc.value.length - at });
    out += doc.value.slice(at);
  }
  return { text: out, runs };
});
const display = computed(() => layout.value.text);
/** The place in the source that a place in the shown text stands for, landing on the fold mark's start. */
function displaySource(at: number) {
  for (const run of layout.value.runs) if (at < run.d + run.len) return run.s + Math.min(at - run.d, run.len);
  return doc.value.length;
}
/** The place in the shown text that a place in the source stands for, landing on the fold mark inside one. */
function sourceDisplay(at: number) {
  let mark = 0;
  for (const run of layout.value.runs) {
    if (run.folded) mark = run.d;
    if (at < run.s) return mark;
    if (at < run.s + run.len) return run.d + (at - run.s);
  }
  return display.value.length;
}
const rich = computed(() => display.value.length < 48000 && !props.wrap);
const lines = computed(() =>
  rich.value
    ? display.value
        .split('\n')
        .map((_, i) => i + 1)
        .join('\n')
    : '',
);
const errorLine = computed(() => Number(props.error?.match(/Line (\d+)/)?.[1]));
const pair = computed(() => {
  if (!rich.value) return undefined;
  const at = displaySource(cursor.value);
  const row = rows.value?.find((r) => r.count && (r.start === at || r.end === at || r.end - 1 === at || r.start + 1 === at));
  // The painted text is the folded one, so the matched pair keeps its shown places.
  return row ? { start: sourceDisplay(row.start), end: sourceDisplay(row.end) } : undefined;
});
const tokens = computed(() => {
  if (!rich.value) return [];
  const source = Array.from(
    display.value.matchAll(
      /"(?:[^"\\]|\\.)*"(?=\s*:)|"(?:[^"\\]|\\.)*"|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?|\b(?:true|false|null|export|class|type|interface|final|public|INSERT|CREATE|INTO|VALUES|TABLE|readonly|return|const)\b|\s+|[^]/g,
    ),
    (m) => {
      const t = m[0];
      const cls =
        pair.value && (m.index === pair.value.start || m.index === pair.value.end - 1)
          ? 'matched'
          : t.startsWith('"')
            ? /^\s*:/.test(display.value.slice(m.index + t.length, m.index + t.length + 40))
              ? 'key'
              : 'string'
            : /^-?\d/.test(t)
              ? 'number'
              : /^\w\w/.test(t)
                ? 'literal'
                : '';
      return { t, cls };
    },
  );
  if (!props.missingVariables || !display.value.includes('{{')) return source;
  // Overlay the exact source characters so caret offsets and clipboard text stay intact.
  const missing = new Set(props.missingVariables);
  const out: { t: string; cls: string }[] = [];
  let token = 0,
    at = 0;
  function paintUntil(end: number, cls?: string) {
    while (at < end && token < source.length) {
      const current = source[token]!;
      const take = Math.min(end - at, current.t.length);
      out.push({ t: current.t.slice(0, take), cls: cls ?? current.cls });
      at += take;
      if (take === current.t.length) token++;
      else current.t = current.t.slice(take);
    }
  }
  for (const match of display.value.matchAll(/\{\{\s*([^{}\r\n]{1,128}?)\s*\}\}/g)) {
    paintUntil(match.index);
    paintUntil(match.index + match[0].length, missing.has(match[1]!) ? 'variable missing' : 'variable');
  }
  paintUntil(display.value.length);
  return out;
});
function sync() {
  const el = input.value;
  if (!el) return;
  if (paint.value) {
    paint.value.scrollTop = el.scrollTop;
    paint.value.scrollLeft = el.scrollLeft;
  }
  if (gutter.value) gutter.value.scrollTop = el.scrollTop;
}
function scroll() {
  sync();
  const el = input.value!;
  emit('scroll', el.scrollTop / Math.max(1, el.scrollHeight - el.clientHeight));
}
function move(ratio: number) {
  const el = input.value;
  if (el && Math.abs(el.scrollTop - ratio * (el.scrollHeight - el.clientHeight)) > 1)
    el.scrollTop = ratio * (el.scrollHeight - el.clientHeight);
}
function position() {
  const el = input.value;
  if (!el) return;
  cursor.value = el.selectionStart;
  const before = display.value.slice(0, cursor.value);
  line.value = 1;
  for (let i = before.indexOf('\n'); i >= 0; i = before.indexOf('\n', i + 1)) line.value++;
  emit('cursor', line.value, cursor.value - before.lastIndexOf('\n'));
}
async function reveal(start: number, end = start) {
  folds.value = [];
  await nextTick();
  const el = input.value;
  if (!el) return;
  const shown = sourceDisplay(start),
    shownEnd = sourceDisplay(end);
  el.focus();
  el.setSelectionRange(shown, shownEnd);
  position();
  el.scrollTop = (line.value - 3) * parseFloat(getComputedStyle(el).lineHeight);
  sync();
}
function revealSource(start: number, end = start) {
  const normalized = (at: number) => props.text.slice(0, at).replace(/\r\n/g, '\n').length;
  return reveal(normalized(start), normalized(end));
}
function find(needle: string) {
  if (!needle || !input.value) return false;
  const offset = doc.value.indexOf(needle, input.value.selectionEnd);
  const at = offset >= 0 ? offset : doc.value.indexOf(needle);
  if (at < 0) return false;
  void reveal(at, at + needle.length);
  return true;
}
function foldHere() {
  const at = displaySource(cursor.value);
  const hit = folds.value.find((f) => at >= f.start && at <= f.end);
  if (hit) {
    folds.value = folds.value.filter((f) => f !== hit);
    return;
  }
  // The deepest region under the caret folds, unless it already holds a folded one inside it.
  const row = rows.value?.findLast((r) => r.count > 0 && r.start <= at && r.end >= at);
  if (row && folds.value.every((f) => row.end <= f.start || f.end <= row.start)) folds.value = [...folds.value, row];
}
watch(doc, () => {
  folds.value = [];
  nextTick(() => {
    position();
    sync();
  });
});
function reset() {
  if (input.value) {
    input.value.setSelectionRange(0, 0);
    input.value.scrollLeft = 0;
    input.value.scrollTop = 0;
    position();
    sync();
  }
}
const foldCount = computed(() => folds.value.length);
defineExpose({ move, revealSource, reveal, find, foldHere, fold: foldCount, reset });
</script>
<template>
  <div class="editor" :class="{ rich }">
    <pre v-if="rich" ref="gutter" class="numbers" aria-hidden="true">{{ lines }}</pre>
    <div class="field">
      <pre
        v-if="rich"
        ref="paint"
        class="paint"
        :data-testid="readonly ? 'preview-output' : undefined"
        aria-hidden="true"
      ><span v-if="errorLine" class="errorline" :style="{top:'calc(10px + '+(errorLine-1)+' * 1.65em)'}"/><span v-else-if="!readonly" class="current" :style="{top:'calc(10px + '+(line-1)+' * 1.65em)'}"/><span v-for="(token,i) in tokens" :key="i" :class="token.cls">{{token.t}}</span></pre>
      <textarea
        :id="id"
        ref="input"
        class="selectable"
        :aria-label="label"
        :readonly="readonly || folds.length > 0"
        :value="display"
        :wrap="wrap ? 'soft' : 'off'"
        :spellcheck="false"
        autocapitalize="off"
        autocomplete="off"
        autocorrect="off"
        :placeholder="
          readonly
            ? 'Your result appears here'
            : label === 'Compare against JSON'
              ? 'Paste the second document…'
              : 'Paste text, open a file or drop it here…'
        "
        @input="emit('change', ($event.target as HTMLTextAreaElement).value)"
        @scroll="scroll"
        @click="position"
        @keyup="position"
        @select="position"
      />
    </div>
  </div>
</template>
<style scoped>
.editor,
.field {
  display: flex;
  flex: 1;
  min-width: 0;
  min-height: 0;
  position: relative;
  overflow: hidden;
}
pre,
textarea {
  font:
    var(--size)/1.65 ui-monospace,
    SFMono-Regular,
    Menlo,
    Consolas,
    monospace;
  font-variant-ligatures: none;
  letter-spacing: 0;
  padding: 10px 12px;
  tab-size: 4;
  margin: 0;
  border: 0;
  border-radius: 0;
  color: var(--ink);
  background: transparent;
  white-space: pre;
  text-align: left;
  overflow: hidden;
  overflow-wrap: normal;
  word-break: normal;
}
textarea,
.paint {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  resize: none;
}
textarea {
  outline: none;
  overflow: auto;
  user-select: text;
}
textarea[wrap='soft'] {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
textarea::placeholder {
  color: var(--muted);
  white-space: pre-wrap;
}
.rich textarea {
  color: transparent;
  caret-color: var(--ink);
}
.rich textarea::selection {
  background: color-mix(in srgb, var(--action) 28%, transparent);
  color: transparent;
}
.numbers {
  min-width: 3.4em;
  text-align: right;
  padding-inline: 8px 12px;
  color: var(--faint);
  user-select: none;
  border-right: 1px solid color-mix(in srgb, var(--line) 60%, transparent);
}
.paint {
  pointer-events: none;
  user-select: none;
  isolation: isolate;
}
.current,
.errorline {
  position: absolute;
  left: 0;
  right: 0;
  height: 1.65em;
  z-index: -1;
  background: color-mix(in srgb, var(--tint) 50%, transparent);
}
.errorline {
  background: var(--danger-tint);
  border-bottom: 1px dotted var(--danger);
}
.variable {
  color: var(--api-ink);
  background: var(--api-soft);
}
.variable.missing {
  color: var(--danger);
  background: var(--danger-tint);
  text-decoration: underline dotted;
}
.matched {
  background: var(--line);
  outline: 1px solid var(--action);
}
.key {
  color: light-dark(#255995, #96c8ff);
}
.string {
  color: var(--action);
}
.number {
  color: var(--warn);
}
.literal {
  color: light-dark(#813ba3, #daabff);
}
</style>
