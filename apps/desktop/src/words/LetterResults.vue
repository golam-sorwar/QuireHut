<script lang="ts">
/** What became of the letter of one row. */
export interface Result {
  sourceRow: number;
  name: string;
  /** `kept` was there before and was not written again. With `conflict` another file has the name, and it stays. */
  state: 'saved' | 'kept' | 'conflict' | 'failed' | 'waiting';
  problem?: string | null;
}
const words = { saved: 'Saved', kept: 'Already there', conflict: 'Not saved', failed: 'Failed', waiting: 'Not started' };
/** More rows than this are counted and not shown. */
const SHOWN = 200;
</script>
<script setup lang="ts">
import { computed, ref } from 'vue';
const props = defineProps<{ results: Result[]; folder: boolean }>();
const open = computed(() => props.results.filter((r) => r.state !== 'saved' && r.state !== 'kept'));
const only = ref(false);
const rows = computed(() => (only.value && open.value.length ? open.value : props.results));
</script>
<template>
  <section aria-label="Results">
    <h3>Results</h3>
    <p>{{ results.length - open.length }} of {{ results.length }} letters are in the {{ folder ? 'folder' : 'saved file' }}.</p>
    <label v-if="open.length"><input v-model="only" type="checkbox" /> Show only the {{ open.length }} without a letter</label>
    <div class="scroll" tabindex="0" aria-label="Letters by row">
      <table>
        <thead>
          <tr>
            <th>Row</th>
            <th>Letter</th>
            <th>Result</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="r of rows.slice(0, SHOWN)" :key="r.sourceRow">
            <td>{{ r.sourceRow }}</td>
            <td>{{ r.name }}</td>
            <td>{{ words[r.state] }}{{ r.problem ? ' · ' + r.problem : '' }}</td>
          </tr>
        </tbody>
      </table>
    </div>
    <p v-if="rows.length > SHOWN">{{ rows.length - SHOWN }} more are not shown here.</p>
  </section>
</template>
<style scoped>
section {
  margin-bottom: 16px;
}
h3 {
  font-size: 14px;
  font-weight: 600;
}
.scroll {
  max-height: 220px;
  overflow: auto;
}
table {
  width: 100%;
  border-collapse: collapse;
}
th,
td {
  text-align: left;
  vertical-align: top;
  padding: 4px 8px 4px 0;
  overflow-wrap: anywhere;
}
</style>
