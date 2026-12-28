<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { compare } from '@/lib/studio/transform';
import { defaults } from '@/lib/studio/document';
import { fieldPath } from './path';
import type { Other } from './response';
/** What changed between this answer and an earlier one or a saved example. */
const props = defineProps<{ status: number; body: string; others: readonly Other[] }>();
const chosen = ref(0);
watch(
  () => props.others,
  () => (chosen.value = 0),
);
const other = computed(() => props.others[chosen.value]);
const most = 100;
const steps = (pointer: string) =>
  pointer
    .split('/')
    .slice(1)
    .map((step) => step.replaceAll('~1', '/').replaceAll('~0', '~'));
const changes = computed(() => {
  const before = other.value?.body ?? '',
    after = props.body;
  try {
    // JSON is compared by its fields, so that a different layout or order of names says nothing.
    return compare(before, after, { ...defaults, compare: 'Semantic' })
      .diffs.slice(0, most + 1)
      .map((d) => ({
        place: fieldPath(steps(d.path)) || 'Whole answer',
        before: d.left,
        after: d.right,
      }));
  } catch {
    const a = before.split('\n'),
      b = after.split('\n'),
      out = [];
    for (let i = 0; i < Math.max(a.length, b.length) && out.length <= most; i++)
      if (a[i] !== b[i]) out.push({ place: 'Line ' + (i + 1), before: a[i], after: b[i] });
    return out;
  }
});
const short = (text: string) => (text.length > 600 ? text.slice(0, 600) + '…' : text);
</script>
<template>
  <div class="line">
    <label
      >Compare with
      <select v-model.number="chosen" class="select" aria-label="Compare with">
        <option v-for="(item, i) in others" :key="i" :value="i">{{ item.label }}</option>
      </select></label
    >
    <span v-if="other && other.status !== status">Status {{ other.status }} → {{ status }}</span>
  </div>
  <p class="hint" role="status">
    {{
      changes.length > most
        ? 'First ' + most + ' changes'
        : changes.length
          ? changes.length + (changes.length === 1 ? ' change' : ' changes')
          : 'The two answers match.'
    }}
  </p>
  <div v-for="change in changes.slice(0, most)" :key="change.place" class="change">
    <strong>{{ change.place }}</strong>
    <div v-if="change.before !== undefined" class="before"><span class="sr">Before </span>− {{ short(change.before) }}</div>
    <div v-if="change.after !== undefined" class="after"><span class="sr">Now </span>+ {{ short(change.after) }}</div>
  </div>
</template>
<style scoped>
label {
  display: flex;
  align-items: center;
  gap: 8px;
}
.select {
  width: auto;
  max-width: 280px;
  height: 32px;
}
.change {
  padding: 8px 0;
  border-bottom: 1px solid var(--line);
  font: 13px/1.6 var(--mono);
  overflow-wrap: anywhere;
}
.before {
  color: var(--danger);
}
.after {
  color: var(--tint-ink);
}
</style>
