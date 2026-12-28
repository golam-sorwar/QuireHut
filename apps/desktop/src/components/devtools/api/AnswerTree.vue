<script setup lang="ts">
import { computed, nextTick, ref, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ContextMenu from '@/components/work/ContextMenu.vue';
import type { JsonRead } from '@/lib/exact_json';
import { indexDocument } from '@/lib/studio/document';
import { fieldPath } from './path';
/** An answer as a list that folds. Each entry can give its path, as checks use it, and its value. */
const props = defineProps<{ source: string; doc: JsonRead & { ok: true } }>();
const emit = defineEmits<{ copy: [text: string] }>();
const finding = defineModel<boolean>('finding', { required: true });
const size = 200;
const rows = computed(() => {
  try {
    return indexDocument(props.source, props.doc);
  } catch {
    return [];
  }
});
type Row = (typeof rows.value)[number];
const search = ref(''),
  page = ref(0),
  folded = ref(new Set<number>()),
  chosen = ref<Row>();
watch([search, () => props.source], () => (page.value = 0));
watch(rows, () => {
  folded.value = new Set();
  chosen.value = undefined;
});
const filtered = computed(() => {
  const out: Row[] = [],
    q = finding.value ? search.value.toLowerCase() : '';
  for (let i = 0; i < rows.value.length; i++) {
    const row = rows.value[i]!;
    if (!q || row.key.toLowerCase().includes(q) || (!row.count && row.preview.toLowerCase().includes(q))) out.push(row);
    if (!q && folded.value.has(row.id)) i = row.last;
  }
  return out;
});
function steps(row: Row) {
  const list: Row[] = [];
  for (let at = row; at.parent >= 0; at = rows.value[at.parent]!) list.unshift(at);
  return list;
}
const path = (row: Row) => fieldPath(steps(row).map((at) => at.key));
/** A name that comes twice has no path of its own, and a check cannot tell which of the two is meant. */
const unclear = computed(() => {
  const twice = new Set(rows.value.filter((r) => r.duplicate).map((r) => r.parent + ' ' + r.key));
  return (row: Row) => twice.size > 0 && steps(row).some((at) => twice.has(at.parent + ' ' + at.key));
});
const reason = 'This name appears more than once, so a path cannot tell which value is meant.';
function value(row: Row) {
  const text = props.source.slice(row.start, row.end);
  return row.kind === 'string' ? (JSON.parse(text) as string) : text;
}
function press(row: Row) {
  chosen.value = row;
  if (!row.count || (finding.value && search.value)) return;
  if (!folded.value.delete(row.id)) folded.value.add(row.id);
}
const every = computed(() => rows.value.filter((r) => r.count && r.parent >= 0));
function fold(all: boolean) {
  folded.value = new Set(all ? every.value.map((r) => r.id) : []);
  page.value = 0;
}
const menu = useTemplateRef<InstanceType<typeof ContextMenu>>('menu'),
  input = useTemplateRef<HTMLInputElement>('input');
function show(event: MouseEvent, row: Row) {
  chosen.value = row;
  void menu.value?.show(event, [
    { label: 'Copy path', icon: 'link', disabled: unclear.value(row), run: () => emit('copy', path(row)) },
    { label: 'Copy value', icon: 'copy', run: () => emit('copy', value(row)) },
  ]);
}
watch(finding, (on) => on && void nextTick(() => input.value?.focus()), { immediate: true });
</script>
<template>
  <div class="tools">
    <template v-if="finding">
      <input
        ref="input"
        v-model="search"
        class="input"
        type="search"
        aria-label="Find in response"
        placeholder="Name or value"
        @keydown.esc.stop.prevent="finding = false"
      />
    </template>
    <template v-else>
      <button type="button" class="btn quiet" @click="fold(true)">Fold all</button>
      <button type="button" class="btn quiet" :disabled="!folded.size" @click="fold(false)">Unfold all</button>
    </template>
    <span class="grow" />
    <template v-if="filtered.length > size">
      <button type="button" class="btn quiet" title="Previous" aria-label="Previous rows" :disabled="!page" @click="page--">
        <AppIcon name="up" :size="16" />
      </button>
      <span class="hint">{{ page * size + 1 }}–{{ Math.min(filtered.length, (page + 1) * size) }} of {{ filtered.length }}</span>
      <button
        type="button"
        class="btn quiet"
        title="Next"
        aria-label="Next rows"
        :disabled="filtered.length <= (page + 1) * size"
        @click="page++"
      >
        <AppIcon name="down" :size="16" />
      </button>
    </template>
  </div>
  <p v-if="!filtered.length" class="hint" role="status">No matching fields.</p>
  <button
    v-for="row in filtered.slice(page * size, (page + 1) * size)"
    :key="row.id"
    type="button"
    class="leaf"
    :style="{ paddingLeft: 4 + Math.min(12, row.depth) * 14 + 'px' }"
    :aria-expanded="row.count ? !folded.has(row.id) : undefined"
    :aria-pressed="chosen === row"
    @click="press(row)"
    @contextmenu="show($event, row)"
  >
    <AppIcon v-if="row.count" :name="folded.has(row.id) ? 'chevron' : 'chevron-down'" :size="14" /><i v-else />
    <b>{{ row.parent < 0 ? 'Answer' : row.key }}</b>
    <span v-if="row.count" class="hint">{{ row.kind === 'array' ? '[' + row.count + ']' : '{' + row.count + '}' }}</span>
    <span v-else :class="row.kind">{{ row.preview }}</span>
  </button>
  <div v-if="chosen" class="path">
    <span v-if="unclear(chosen)" class="hint grow" role="status">{{ reason }}</span>
    <code v-else class="clip" :title="path(chosen)">{{ path(chosen) || 'Whole answer' }}</code>
    <button
      v-if="chosen.parent >= 0"
      type="button"
      class="btn quiet"
      :disabled="unclear(chosen)"
      :title="unclear(chosen) ? reason : undefined"
      @click="emit('copy', path(chosen))"
    >
      <AppIcon name="link" :size="16" />Copy path
    </button>
    <button type="button" class="btn quiet" @click="emit('copy', value(chosen))">
      <AppIcon name="copy" :size="16" />Copy value
    </button>
  </div>
  <ContextMenu ref="menu" label="Answer entry" />
</template>
<style scoped>
.tools,
.path {
  position: sticky;
  z-index: 1;
  left: 0;
  display: flex;
  align-items: center;
  gap: 4px;
  background: var(--panel);
}
.tools {
  top: -10px;
  margin: -10px -12px 4px;
  padding: 4px 12px;
}
.path {
  bottom: -10px;
  margin: 8px -12px -10px;
  padding: 4px 12px;
  border-top: 1px solid var(--line);
}
.path code {
  flex: 1 1 60px;
  min-width: 0;
}
.path .btn,
.tools .btn {
  flex: none;
  padding: 0 7px;
}
.input {
  flex: 1 1 120px;
  min-width: 0;
  max-width: 320px;
  height: 32px;
}
.leaf {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 100%;
  min-height: 24px;
  padding: 1px 4px;
  color: var(--ink);
  background: none;
  border: 0;
  border-radius: 4px;
  font: 13px/1.6 var(--mono);
  text-align: left;
  cursor: pointer;
}
.leaf:hover {
  background: var(--sunken);
}
.leaf[aria-pressed='true'] {
  background: var(--api-soft);
}
.leaf > i {
  flex: 0 0 14px;
}
.leaf > svg {
  flex: none;
}
.leaf b {
  flex: none;
  max-width: 60%;
  color: var(--api-blue);
  font-weight: 400;
}
.leaf .string {
  color: var(--tint-ink);
}
.leaf .number {
  color: var(--warn);
}
</style>
