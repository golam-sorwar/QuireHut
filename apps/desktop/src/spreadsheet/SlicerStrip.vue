<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { chose, chosenIn, clicked, MOST_SLICERS, placeOf, type Slicer } from './slicers';
import type { Filter } from './views';

/** Buttons for the values of a column. They filter the table, and the summary beside it follows. */
const props = defineProps<{
  filters: Filter[];
  columns: number[];
  headings: string[];
  /** Changes with the rows and the cells, so that the numbers are read again. */
  scope: unknown;
  busy: boolean;
  read: (columns: number[]) => Promise<{ slices: ([string, number][] | null)[] } | undefined>;
}>();
const emit = defineEmits<{ apply: [filters: Filter[]] }>();
const slicers = defineModel<Slicer[]>({ required: true });
type Value = [text: string, rows: number];
const lists = shallowRef(new Map<number, Value[] | null>()),
  failed = ref(false);
const several = ref<Record<number, boolean>>({}),
  search = ref<Record<number, string>>({});
const MANY = 12;
const cards = computed(() =>
  slicers.value.flatMap((slicer) => {
    const col = placeOf(slicer, props.columns, props.headings);
    if (!col) return [];
    const chosen = chosenIn(props.filters, col),
      low = new Set(chosen.map((v) => v.toLowerCase())),
      list = lists.value.get(col),
      known = new Set(list?.map(([text]) => text.toLowerCase())),
      needle = (search.value[slicer.col] ?? '').trim().toLowerCase();
    // A chosen value that no cell has any more can still be taken back.
    const all = list && [...list, ...chosen.filter((v) => !known.has(v.toLowerCase())).map((v): Value => [v, 0])];
    const values = all
      ?.filter(([text]) => !needle || text.toLowerCase().includes(needle))
      .map(([text, rows]) => ({ text, rows, on: low.has(text.toLowerCase()) }));
    return [
      { slicer, col, name: props.headings[col - 1]!, chosen, values, none: list === null, many: (all?.length ?? 0) > MANY },
    ];
  }),
);
const wanted = computed(() => cards.value.map((c) => c.col).join());
let turn = 0;
watch(
  [() => props.scope, wanted],
  async () => {
    const own = ++turn,
      columns = wanted.value.split(',').filter(Boolean).map(Number);
    if (!columns.length) return;
    try {
      const found = await props.read(columns);
      if (own !== turn || !found) return;
      lists.value = new Map(columns.map((c, i) => [c, found.slices[i] ?? null]));
      failed.value = false;
    } catch {
      if (own === turn) failed.value = true;
    }
  },
  { immediate: true },
);
onBeforeUnmount(() => ++turn);
let last: HTMLElement | undefined;
/** The button that was used keeps the keyboard, although the table changes. */
function send(filters: Filter[], event: Event) {
  if (props.busy) return;
  last = event.currentTarget as HTMLElement;
  emit('apply', filters);
}
defineExpose({ focus: () => void nextTick(() => last?.isConnected && last.focus()) });
function choose(card: (typeof cards.value)[number], text: string, event: MouseEvent) {
  const more = several.value[card.slicer.col] || event.ctrlKey || event.metaKey;
  send(clicked(props.filters, card.col, text, more), event);
}
function close(card: (typeof cards.value)[number], event: Event) {
  if (props.busy) return;
  slicers.value = slicers.value.filter((s) => s !== card.slicer);
  if (card.chosen.length) send(chose(props.filters, card.col, []), event);
}
const free = computed(() =>
  props.headings.flatMap((name, i) => (cards.value.some((c) => c.col === i + 1) ? [] : [{ name, col: props.columns[i]! }])),
);
function add(event: Event) {
  const box = event.target as HTMLSelectElement,
    next = free.value.find((f) => String(f.col) === box.value);
  if (next) slicers.value = [...slicers.value, next];
  box.value = '';
}
</script>
<template>
  <aside class="slicers" aria-label="Slicers">
    <p v-if="failed" class="hint" role="status">The values can’t be read now.</p>
    <section v-for="card in cards" :key="card.slicer.col" role="group" :aria-label="'Slicer ' + card.name">
      <header class="row">
        <strong class="clip" :title="card.name">{{ card.name }}</strong>
        <button
          type="button"
          class="icon-btn"
          :aria-pressed="!!several[card.slicer.col]"
          :aria-label="'Choose several in ' + card.name"
          title="Choose several"
          @click="several[card.slicer.col] = !several[card.slicer.col]"
        >
          <AppIcon name="check" :size="16" />
        </button>
        <button
          type="button"
          class="icon-btn"
          :disabled="!card.chosen.length"
          :aria-label="'Show all of ' + card.name"
          title="Show all"
          @click="send(chose(filters, card.col, []), $event)"
        >
          <AppIcon name="undo" :size="16" />
        </button>
        <button
          type="button"
          class="icon-btn"
          :aria-label="'Close slicer ' + card.name"
          title="Close"
          @click="close(card, $event)"
        >
          <AppIcon name="close" :size="16" />
        </button>
      </header>
      <input
        v-if="card.many"
        v-model="search[card.slicer.col]"
        type="search"
        class="input"
        placeholder="Search"
        :aria-label="'Search in ' + card.name"
      />
      <p v-if="card.none" class="hint">This column has more than 1,000 different values. Use the filter instead.</p>
      <div v-else-if="card.values" class="values">
        <button
          v-for="v in card.values"
          :key="v.text"
          type="button"
          class="value"
          :class="{ pale: !v.rows }"
          :aria-pressed="v.on"
          :aria-label="`${v.text || 'Empty'}, ${v.rows} ${v.rows === 1 ? 'row' : 'rows'}`"
          :title="v.text"
          @click="choose(card, v.text, $event)"
        >
          <span class="clip">{{ v.text || '(Empty)' }}</span><span class="count">{{ v.rows.toLocaleString() }}</span>
        </button>
        <p v-if="!card.values.length" class="hint">No value has these letters.</p>
      </div>
    </section>
    <select v-if="free.length && cards.length < MOST_SLICERS" class="input" aria-label="Add a slicer" :value="''" @change="add">
      <option value="" disabled>Add a slicer…</option>
      <option v-for="f in free" :key="f.col" :value="f.col">{{ f.name }}</option>
    </select>
  </aside>
</template>
<style scoped>
.slicers {
  flex: none;
  width: 200px;
  overflow: auto;
  padding: 8px;
  border-right: 1px solid var(--line);
  background: var(--panel);
}
section {
  border: 1px solid var(--line);
  border-radius: 8px;
  padding: 8px;
  margin-bottom: 8px;
}
header {
  gap: 0;
}
header strong {
  flex: 1;
  min-width: 0;
  font-size: 13px;
}
header [aria-pressed='true'] {
  color: var(--accent);
  background: var(--light);
}
.values {
  max-height: 220px;
  overflow: auto;
  display: grid;
  gap: 2px;
}
section .input {
  margin-bottom: 4px;
}
.value {
  display: flex;
  gap: 8px;
  align-items: center;
  width: 100%;
  min-height: 28px;
  padding: 2px 8px;
  text-align: left;
  color: var(--ink);
  background: var(--canvas);
  border: 1px solid transparent;
  border-radius: 6px;
  font-size: 13px;
}
.value span:first-child {
  flex: 1;
  min-width: 0;
}
.value[aria-pressed='true'] {
  color: var(--accent);
  background: var(--light);
  border-color: var(--accent);
  font-weight: 600;
}
.pale {
  color: var(--muted);
  background: transparent;
}
.count {
  color: var(--muted);
  font-size: 12px;
  font-weight: 400;
}
</style>
