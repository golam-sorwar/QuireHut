<script setup lang="ts">
import { computed, reactive } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import type { WordEditor } from './editor';
import type { Appearance } from './layout';
import { sectionAt } from './paper';
import type { Paper } from './review';

const props = defineProps<{ editor: WordEditor; papers: Paper[] }>();
const emit = defineEmits<{ close: [] }>();
const { blocks, activeRange, looks, loaded, mark } = props.editor;
const range = activeRange();
const selected = blocks.value.slice(range.start, range.end + 1);
const list = selected.some((b) => b.list);
const heights = new Set(
  selected.map((b) => {
    if (b.format?.spacing) return;
    const look = looks.of(b);
    if (look?.lineTwips) return `${look.para?.lineLeast ? 'At least' : 'Exactly'} ${look.lineTwips / 20} pt`;
  }),
);
const fields = reactive(
  (
    [
      ['before', 'Space before (pt)', 0, 72],
      ['after', 'Space after (pt)', 0, 72],
      ['spacing', 'Line spacing (multiple)', 0.5, 4],
      ['indent', 'Start indent (pt)', 0, 288],
      ['right', 'End indent (pt)', 0, 288],
      ['first', 'First line (pt)', -288, 288],
    ] as const
  ).map(([key, label, min, max]) => {
    const original = selected[0]?.format?.[key] ?? undefined;
    const mixed = selected.some((b) => (b.format?.[key] ?? undefined) !== original);
    const scale = key === 'spacing' ? 240 : 20;
    const value = mixed || original === undefined ? '' : String(Number((original / scale).toFixed(4)));
    const disabled = list && (key === 'indent' || key === 'right' || key === 'first');
    const fixed = key === 'spacing' ? (heights.size > 1 ? 'Mixed' : [...heights][0]) : undefined;
    const placeholder = mixed ? 'Mixed' : (fixed ?? 'Unchanged');
    return { key, label, min, max, scale, mixed, original, value, disabled, placeholder };
  }),
);
const plan = computed(() => {
  const changes: Appearance = {};
  for (const { key, label, min, max, scale, mixed, original, value, disabled } of fields) {
    if (disabled || !value.trim()) continue;
    const text = value.trim().replace(',', '.');
    const n = Number(text);
    if (!/^-?(?:\d+\.?\d*|\.\d+)$/.test(text) || n < min || n > max)
      return { problem: `${label}: enter a number from ${min} to ${max}.` };
    const units = Math.round(n * scale);
    if (scale === 20 && Math.abs(units - n * scale) > 1e-8) return { problem: `${label}: use steps of 0.05 pt.` };
    if (mixed || units !== original) changes[key] = units;
  }
  if ('indent' in changes || 'right' in changes || 'first' in changes) {
    let section = sectionAt(blocks.value, range.start);
    for (const b of selected) {
      const p = props.papers[section]!;
      const width = (p.width - p.left - p.right - p.binding - (p.columns - 1) * p.gap) / p.columns;
      const style = looks.of(b)?.para ?? loaded.value?.styles?.normal;
      const start = changes.indent ?? b.format?.indent ?? Math.round((style?.indentLeftPt ?? 0) * 20);
      const end = changes.right ?? b.format?.right ?? Math.round((style?.indentRightPt ?? 0) * 20);
      const first = changes.first ?? b.format?.first ?? Math.round((style?.indentFirstPt ?? 0) * 20);
      if (start + first < 0) return { problem: 'Increase the start indent to fit the hanging first line.' };
      if (width - start - end - Math.max(0, first) < 720) return { problem: 'Reduce the indents to leave 36 pt for text.' };
      if (b.ends) section++;
    }
  }
  return { changes: Object.keys(changes).length ? changes : undefined };
});
function apply() {
  if (!plan.value.changes) return;
  mark(plan.value.changes);
  emit('close');
}
</script>
<template>
  <ModalDialog title="Paragraph settings" @close="emit('close')">
    <p>
      {{ selected.length === 1 ? 'This paragraph' : `${selected.length} paragraphs` }}. Leave a field blank to keep its setting.
    </p>
    <form @submit.prevent="apply">
      <div class="fields">
        <label v-for="field in fields" :key="field.key">
          {{ field.label }}
          <input
            v-model="field.value"
            class="input"
            inputmode="decimal"
            maxlength="12"
            :disabled="field.disabled"
            :aria-label="field.label"
            :placeholder="field.placeholder"
          />
        </label>
      </div>
      <p v-if="list">List levels set the indents.</p>
      <p v-else>For a hanging indent, set a start indent and enter a negative first line.</p>
      <p v-if="plan.problem" role="status">{{ plan.problem }}</p>
      <div class="actions">
        <button class="btn" type="button" @click="emit('close')">Cancel</button>
        <button class="btn primary" type="submit" :disabled="!plan.changes">Apply</button>
      </div>
    </form>
  </ModalDialog>
</template>
<style scoped>
form,
.fields {
  display: grid;
  gap: var(--gap-3);
}
.fields {
  grid-template-columns: repeat(2, minmax(0, 1fr));
}
label {
  display: grid;
  gap: var(--gap-1);
}
</style>
