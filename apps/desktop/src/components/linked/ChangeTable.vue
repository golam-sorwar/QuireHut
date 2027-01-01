<script setup lang="ts">
import { computed } from 'vue';
import type { LinkedDifference } from '@/bindings/LinkedDifference';
import { columnName } from '@/components/grid/grid';
import { plural } from '@/lib/format';
/** What a refresh would change, before it is applied. */
const props = defineProps<{
  difference: LinkedDifference;
  /** The place of the first cell, counted from one. */
  at: { row: number; column: number };
  /** Values are shown as they are typed. A sheet marks text that looks like a number with an apostrophe. */
  show?: (value: string) => string;
}>();
const summary = computed(() => {
  const { cells, more, addedRows, removedRows } = props.difference;
  const parts = [`${plural(cells.length + more, 'cell')} ${cells.length + more === 1 ? 'differs' : 'differ'}`];
  if (addedRows) parts.push(`${plural(addedRows, 'row')} more`);
  if (removedRows) parts.push(`${plural(removedRows, 'row')} fewer`);
  return parts.join(' · ');
});
const text = (value: string | null) => (value === null ? '' : (props.show?.(value) ?? value));
</script>
<template>
  <p role="status">{{ summary }}</p>
  <div v-if="difference.cells.length" class="changes scroll" tabindex="0" role="region" aria-label="Changed cells">
    <table>
      <thead>
        <tr>
          <th scope="col">Cell</th>
          <th scope="col">Before</th>
          <th scope="col">After</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="item of difference.cells" :key="item.row + ':' + item.column">
          <th scope="row">{{ columnName(at.column + item.column) + (at.row + item.row) }}</th>
          <td>
            <bdi>{{ text(item.before) }}</bdi>
          </td>
          <td>
            <bdi>{{ text(item.after) }}</bdi>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
  <p v-if="difference.more" class="hint">{{ plural(difference.more, 'more cell') }} not listed here.</p>
</template>
<style scoped>
.changes {
  max-height: 42vh;
  max-width: 100%;
  overflow: auto;
}
table {
  border-collapse: collapse;
  font-size: 13px;
  font-variant-numeric: tabular-nums;
}
th,
td {
  border: 1px solid var(--line);
  padding: 4px 8px;
  max-width: 28ch;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  text-align: start;
  vertical-align: top;
}
th {
  background: var(--sunken);
}
</style>
