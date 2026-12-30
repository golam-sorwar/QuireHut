<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue';
import SidePanel from '@/components/work/SidePanel.vue';
import { plural } from '@/lib/format';
import { audit, type ReadCells } from './audit';
import { reason } from './read';
import type { SheetTab } from './tabs';

const props = defineProps<{
  scope: {
    name: string;
    rows: number;
    heading: number;
    sourceColumns: number[];
    notices: string[];
    book: { notices: string[] };
    aside?: { manual?: boolean; protected: boolean } | null;
  };
  tabs: SheetTab[];
  headings: string[];
  selected: number;
  read: ReadCells;
  busy: boolean;
  editable: boolean;
}>();
const emit = defineEmits<{ close: []; visit: [row: number, column: number, tool?: string] }>();
const sheets = computed(() => props.tabs.filter((t) => !t.removed));
const notices = computed(() => [...new Set([...(props.scope.book.notices ?? []), ...props.scope.notices])]);
const column = computed(() => (props.scope.sourceColumns.length > 64 ? props.selected : 0));
const result = shallowRef<Awaited<ReturnType<typeof audit>>>();
const done = ref(0),
  problem = ref(''),
  stopped = ref(false);
const labels = {
  errors: ['error', 'errors', 'Check the error and its inputs.'],
  doubtful: ['unconfirmed formula', 'unconfirmed formulas', 'Check the formula before relying on the result.'],
  blankResult: ['blank result', 'blank results', 'These cells have formulas. Leave them in place when filling gaps.'],
  spaces: ['with extra spaces', 'with extra spaces', 'Review leading or trailing spaces in Clean.'],
  empty: ['empty cell', 'empty cells', 'Filter for empty cells before filling gaps.'],
  repeats: ['repeat', 'repeats', 'Compare repeated values before removing rows.'],
  codes: ['with leading zeros', 'with leading zeros', 'Keep leading zeros by leaving these values as text.'],
} as const;
watch(
  [() => props.scope, column, () => props.busy, stopped],
  async (_, __, cleanup) => {
    let current = true;
    cleanup(() => {
      current = false;
    });
    done.value = 0;
    problem.value = '';
    result.value = undefined;
    if (props.busy || stopped.value) return;
    try {
      const report = await audit(props.scope, props.selected, props.read, (n) => {
        if (current) done.value = n;
        return current;
      });
      if (current) result.value = report;
    } catch (e) {
      if (current) problem.value = reason(e);
    }
  },
  { immediate: true },
);
</script>

<template>
  <SidePanel size="sheet" title="Check workbook" @close="emit('close')">
    <div class="stack">
      <strong>{{ plural(sheets.length, 'sheet') }} · {{ sheets.filter((s) => s.hidden).length }} hidden</strong>
      <p v-for="notice in notices" :key="notice">{{ notice }}</p>
      <h3>{{ scope.name }}</h3>
      <p v-if="scope.aside?.protected">This sheet is protected.</p>
      <p v-if="scope.aside?.manual">Calculation is manual. Calculate before checking results.</p>
      <p>Only visible rows below the heading on this sheet are checked. Nothing is changed.</p>
      <p v-if="column">More than 64 columns. Only the selected column is checked.</p>
      <p v-if="problem" role="alert">{{ problem }}</p>
      <p v-else-if="busy" role="status">Waiting for the sheet…</p>
      <button v-else-if="stopped" class="btn" @click="stopped = false">Check again</button>
      <template v-else-if="!result">
        <p role="status">Checking… {{ plural(done, 'row') }}</p>
        <button class="btn" @click="stopped = true">Stop checking</button>
      </template>
      <p v-else-if="!result.count" role="status">No visible data rows to check.</p>
      <template v-else>
        <strong v-if="result.count < result.total" role="status"
          >Sample: first {{ result.count.toLocaleString() }} of {{ plural(result.total, 'row') }} (50,000 cells at most).</strong
        >
        <strong v-else role="status">Checked {{ plural(result.count, 'row') }}.</strong>
        <p>
          Repeats count exact values of the same type after the first. Counts of distinct values exclude blanks, errors and
          unconfirmed results.
        </p>
        <section v-for="s in result.report" :key="s.column" class="stack">
          <strong>{{ s.letter }} · {{ headings[s.column - 1] }}</strong>
          <p>{{ s.distinct }} distinct · {{ plural(s.formulas, 'formula') }}</p>
          <p v-if="s.numbers">{{ plural(s.numbers, 'number') }} · {{ s.min }} to {{ s.max }}</p>
          <p v-if="s.text || s.dates || s.booleans">
            {{ s.text }} text · {{ plural(s.dates, 'date') }} · {{ s.booleans }} true or false
          </p>
          <p v-if="s.text && s.numbers">Check why text and numbers share this column.</p>
          <template v-for="([one, many, suggestion], key) in labels" :key="key">
            <p v-if="s.examples[key]">
              <button
                class="btn"
                :aria-label="'Go to ' + s.letter + s.examples[key].source"
                @click="emit('visit', s.examples[key].row, s.column)"
              >
                {{ s.letter }}{{ s.examples[key].source }}
              </button>
              {{ plural(s.examples[key].count, one, many) }}. {{ suggestion }}
            </p>
          </template>
          <button
            v-if="s.examples.spaces && editable"
            class="btn"
            @click="emit('visit', s.examples.spaces.row, s.column, 'Clean')"
          >
            Open Clean for column {{ s.letter }}
          </button>
          <button
            v-if="s.examples.empty || s.examples.repeats"
            class="btn"
            @click="emit('visit', scope.heading + 1, s.column, 'Filter')"
          >
            Filter column {{ s.letter }}
          </button>
          <button
            v-if="s.examples.doubtful"
            class="btn"
            @click="emit('visit', s.examples.doubtful.row, s.column, 'Trace formula')"
          >
            Trace {{ s.letter }}{{ s.examples.doubtful.source }}
          </button>
        </section>
      </template>
    </div>
  </SidePanel>
</template>

<style scoped>
section {
  padding-top: 12px;
  border-top: 1px solid var(--line);
}
</style>
