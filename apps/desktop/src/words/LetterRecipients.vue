<script setup lang="ts">
import { computed, ref, watch } from 'vue';

interface Recipient {
  sourceRow: number;
  name: string;
  id: string;
  hidden: boolean;
  missing: string[];
  blank: boolean;
}
const props = defineProps<{ rows: Recipient[]; busy: boolean }>();
const included = defineModel<Set<number>>({ required: true });
const current = defineModel<number>('current', { required: true });
const filter = ref('all');
const checked = computed(() => {
  // A repeated name can belong to two people. Flag both rows, never change either tick.
  const name = (r: Recipient) => r.name.trim().replace(/\s+/g, ' ').toLowerCase();
  const names = new Map<string, number>(),
    ids = new Map<string, number>();
  for (const r of props.rows) {
    const key = name(r),
      id = r.id.trim();
    if (key) names.set(key, (names.get(key) ?? 0) + 1);
    if (id) ids.set(id, (ids.get(id) ?? 0) + 1);
  }
  return props.rows.map((r, index) => {
    const issues = [];
    if (r.hidden) issues.push('Hidden row');
    if (r.blank) issues.push('Empty letter');
    if (r.missing.length) issues.push('Missing: ' + r.missing.join(', '));
    if ((ids.get(r.id.trim()) ?? 0) > 1) issues.push('Possible duplicate ID');
    if ((names.get(name(r)) ?? 0) > 1) issues.push('Possible duplicate name');
    return { ...r, index, status: issues.join(' · ') };
  });
});
const needsReview = computed(() => checked.value.filter((r) => r.status));
const filtered = computed(() =>
  filter.value === 'review'
    ? needsReview.value
    : filter.value === 'ready'
      ? checked.value.filter((r) => !r.status)
      : checked.value,
);
// Bound the number of keyboard stops before the letter preview and save controls.
const pageSize = 50;
const start = ref(0);
const list = ref<HTMLElement>();
watch(filter, () => {
  start.value = 0;
});
watch(current, (index) => {
  const at = filtered.value.findIndex((r) => r.index === index);
  if (at >= 0) start.value = Math.floor(at / pageSize) * pageSize;
});
watch(
  [current, start, filter],
  () => {
    const pane = list.value;
    if (!pane) return;
    const row = pane.querySelector('tr.active');
    if (!row) {
      pane.scrollTop = 0;
      return;
    }
    // Scroll just the list: the preview selector must stay put in the stacked layout.
    const bounds = row.getBoundingClientRect();
    const top = pane.querySelector('thead')!.getBoundingClientRect().bottom;
    const bottom = pane.getBoundingClientRect().bottom;
    if (bounds.top < top) pane.scrollTop += bounds.top - top;
    else if (bounds.bottom > bottom) pane.scrollTop += bounds.bottom - bottom;
  },
  { flush: 'post' },
);
</script>
<template>
  <section class="review" aria-label="Recipients">
    <div class="summary">
      <strong role="status">{{ included.size }} of {{ rows.length }} included</strong>
      <select v-model="filter" aria-label="Recipient status" class="input">
        <option value="all">All recipients ({{ rows.length }})</option>
        <option value="ready">Ready ({{ rows.length - needsReview.length }})</option>
        <option value="review">Needs a look ({{ needsReview.length }})</option>
      </select>
    </div>
    <div ref="list" class="scroll">
      <table v-if="filtered.length" aria-label="Review recipients">
        <thead>
          <tr>
            <th>Include</th>
            <th>Row</th>
            <th>Name</th>
            <th>Status</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="r of filtered.slice(start, start + pageSize)" :key="r.sourceRow" :class="{ active: current === r.index }">
            <td>
              <input
                type="checkbox"
                :aria-label="`Include row ${r.sourceRow}`"
                :disabled="busy"
                v-model="included"
                :value="r.sourceRow"
              />
            </td>
            <td>
              <button
                class="btn quiet"
                :aria-label="`Show letter for row ${r.sourceRow}`"
                :aria-pressed="current === r.index"
                @click="current = r.index"
              >
                {{ r.sourceRow }}
              </button>
            </td>
            <td>
              {{ r.name }}
              <div v-if="r.id" class="muted">{{ r.id }}</div>
            </td>
            <td>{{ r.status || 'Ready' }}</td>
          </tr>
        </tbody>
      </table>
      <p v-else>No recipients match this filter.</p>
    </div>
    <div v-if="filtered.length > pageSize" class="summary">
      <button class="btn" :disabled="!start" @click="start -= pageSize">Previous rows</button>
      {{ start + 1 }}–{{ Math.min(start + pageSize, filtered.length) }}
      <button class="btn" :disabled="start + pageSize >= filtered.length" @click="start += pageSize">Next rows</button>
    </div>
  </section>
</template>
<style scoped>
.review {
  display: flex;
  flex-direction: column;
  min-height: 0;
  min-width: 0;
  gap: var(--gap-2);
}
.summary {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--gap-2);
  flex-wrap: wrap;
}
.scroll {
  overflow: auto;
}
table {
  width: 100%;
  border-spacing: 0;
  table-layout: fixed;
  overflow-wrap: anywhere;
  font-size: var(--text-s);
}
td,
th {
  padding: var(--gap-2) var(--gap-1);
  text-align: left;
  border-bottom: 1px solid var(--line);
}
th {
  position: sticky;
  top: 0;
  background: var(--raised);
}
th:nth-child(1),
th:nth-child(2) {
  width: 5em;
}
td:first-child {
  text-align: center;
}
.active {
  background: var(--light);
}
.btn {
  padding: var(--gap-1);
}
@media (max-width: 940px) {
  .review {
    max-height: 56vh;
  }
}
</style>
