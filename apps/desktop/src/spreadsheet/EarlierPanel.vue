<script setup lang="ts">
import { computed } from 'vue';
import SidePanel from '@/components/work/SidePanel.vue';
import { plural } from '@/lib/format';
import { said, type ComparedSheet, type earlierWorkbook } from './earlier';
import { sheetTarget } from './trace';
/** What differs from an earlier file, with the cells that can be put back. The list lives outside, because putting cells back opens the sheet anew. */
const props = defineProps<{ work: ReturnType<typeof earlierWorkbook>; busy: boolean; editable: boolean }>();
const emit = defineEmits<{ close: []; visit: [target: string] }>();
const { file, found, rows, only, chosen, working, problem, stale, free } = props.work;
const still = computed(() => props.busy || !!working.value);
const lines = (rows: number[], all: number) => rows.join(', ') + (all > rows.length ? '…' : '');
/** What can only be told and not put back here. */
function moved(s: ComparedSheet) {
  const out: string[] = [];
  if (s.added) out.push(`New: ${plural(s.added, 'row')} (${lines(s.addedRows, s.added)})`);
  if (s.removed) out.push(`Gone: ${plural(s.removed, 'row')} (${lines(s.removedRows, s.removed)} in the earlier file)`);
  if (s.addedColumns) out.push(`New: ${plural(s.addedColumns, 'column')}`);
  if (s.removedColumns) out.push(`Gone: ${plural(s.removedColumns, 'column')}`);
  if (s.results) out.push(`${plural(s.results, 'formula')} with another result`);
  return out.map((text) => `${s.name} · ${text}`);
}
const notes = computed(() => {
  const f = found.value;
  if (!f) return [];
  const names = (list: string[]) => list.map((n) => `“${n}”`).join(', ');
  return [
    ...f.sheets.flatMap(moved),
    ...(f.onlyNow.length ? [`Only in this workbook: ${names(f.onlyNow)}`] : []),
    ...(f.onlyThen.length ? [`Only in the earlier file: ${names(f.onlyThen)}`] : []),
    ...(f.unread.length ? [`Could not be read, so not compared: ${names(f.unread)}`] : []),
  ];
});
</script>

<template>
  <SidePanel size="sheet" title="Earlier workbook" @close="emit('close')">
    <div class="stack">
      <p class="hint">
        Compare with an earlier copy and put back only the cells you choose. Both files stay as they are until you save.
      </p>
      <button class="btn" :disabled="still" @click="work.choose()">
        {{ file ? 'Choose another file…' : 'Choose the earlier file…' }}
      </button>
      <strong v-if="file">{{ file.name }}</strong>
      <p v-if="problem" role="alert">{{ problem }}</p>
      <p v-if="working" role="status">{{ working }}</p>
      <template v-else-if="found">
        <div v-if="stale" class="stack" role="status">
          <p>The workbook changed since. Compare again before you put cells back.</p>
          <button class="btn" :disabled="still" @click="work.compare()">Compare again</button>
        </div>
        <strong role="status">{{
          found.count ? plural(found.count, 'cell') + (found.count === 1 ? ' differs.' : ' differ.') : 'No cell differs.'
        }}</strong>
        <p v-if="found.listed < found.count">
          The first {{ found.listed.toLocaleString() }} are listed. Put some back and compare again to see more.
        </p>
        <details v-if="notes.length" :open="notes.length < 6">
          <summary>Rows, columns and sheets</summary>
          <p v-for="note in notes" :key="note">{{ note }}</p>
          <p class="hint">These are not put back here. Copy them from the earlier file.</p>
        </details>
        <template v-if="found.count">
          <label v-if="found.sheets.length > 1"
            >Sheet<select
              class="input"
              :value="only"
              :disabled="still || stale"
              @change="work.show(Number(($event.target as HTMLSelectElement).value))"
            >
              <option :value="-1">All sheets</option>
              <option v-for="(s, i) in found.sheets" :key="s.name" :value="i" :disabled="!s.listed">
                {{ s.name }} ({{ s.count.toLocaleString() }})
              </option>
            </select></label
          >
          <div v-if="editable" class="row actions">
            <button class="btn primary" :disabled="still || stale || !chosen.size" @click="work.putBack(false)">
              Put back {{ chosen.size ? plural(chosen.size, 'cell') : 'chosen cells' }}
            </button>
            <button class="btn" :disabled="still || stale || !free" @click="work.putBack(true)">
              Put back all {{ free.toLocaleString() }}
            </button>
          </div>
          <p v-else class="hint">This sheet can only be read, so nothing can be put back.</p>
          <ul class="stack">
            <li v-for="d in rows" :key="d.id" class="stack">
              <label class="row">
                <input
                  v-if="editable"
                  type="checkbox"
                  :checked="chosen.has(d.id)"
                  :disabled="still || stale || !!work.why(d)"
                  @change="work.pick(d, ($event.target as HTMLInputElement).checked)"
                />
                <strong>{{ found.sheets.length > 1 ? d.sheet + ' · ' : '' }}{{ d.cell }}</strong>
                <span v-if="d.from" class="hint">was {{ d.from }}</span>
              </label>
              <p><span class="hint">Earlier</span> {{ said(d.was) }}</p>
              <p><span class="hint">Now</span> {{ said(d.now) }}</p>
              <p v-if="editable && work.why(d)" class="hint">{{ work.why(d) }}</p>
              <button
                class="btn quiet"
                :disabled="still"
                :aria-label="`Go to ${d.sheet}, ${d.cell}`"
                @click="emit('visit', sheetTarget(d.sheet, d.cell))"
              >
                Go to cell
              </button>
            </li>
          </ul>
          <button v-if="rows.length < found.total" class="btn" :disabled="still || stale" @click="work.page(rows.length)">
            Show more ({{ (found.total - rows.length).toLocaleString() }} left)
          </button>
        </template>
      </template>
    </div>
  </SidePanel>
</template>

<style scoped>
ul {
  margin: 0;
  padding: 0;
  list-style: none;
}
li {
  gap: 4px;
  padding-top: 12px;
  border-top: 1px solid var(--line);
  overflow-wrap: anywhere;
}
li .btn {
  justify-self: start;
}
.actions {
  flex-wrap: wrap;
}
summary {
  cursor: pointer;
}
</style>
