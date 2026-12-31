<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue';
import { columnName } from '@/components/grid/grid';
import SidePanel from '@/components/work/SidePanel.vue';
import { plural } from '@/lib/format';
import { audit, worth, type AskAudit, type ColumnReport, type Finding, type SheetReport } from './audit';
import { reason } from './read';
import type { SheetTab } from './tabs';
import { sheetTarget } from './trace';

const props = defineProps<{
  scope: { notices: string[]; book: { notices: string[] }; aside?: { manual?: boolean } | null };
  tabs: SheetTab[];
  /** The name in the file of the sheet on the screen. */
  sheet: string;
  ask: AskAudit;
  busy: boolean;
  editable: boolean;
}>();
const emit = defineEmits<{ close: []; visit: [target: string, tool?: string] }>();
const sheets = computed(() => props.tabs.filter((t) => !t.removed));
const notices = computed(() => [...new Set([...(props.scope.book.notices ?? []), ...props.scope.notices])]);
const reports = shallowRef<SheetReport[]>([]);
const total = ref(0),
  row = ref(0),
  problem = ref(''),
  stopped = ref(false),
  finished = ref(false);
/** Columns that are listed at once. A sheet can have thousands. */
const STEP = 50;
const listed = ref<Record<string, number>>({}),
  everything = ref(false);
const labels: Record<Finding, readonly [string, string, string]> = {
  errors: ['error', 'errors', 'Check the error and its inputs.'],
  doubtful: ['unconfirmed formula', 'unconfirmed formulas', 'Check the formula before relying on the result.'],
  typed: ['typed value among formulas', 'typed values among formulas', 'Check why these cells have no formula.'],
  blankResult: ['blank result', 'blank results', 'These cells have formulas. Leave them in place when filling gaps.'],
  spaces: ['with extra spaces', 'with extra spaces', 'Review leading or trailing spaces in Clean.'],
  textNumbers: ['number kept as text', 'numbers kept as text', 'Sums leave these out. Type them again as numbers.'],
  codes: ['with leading zeros', 'with leading zeros', 'Keep leading zeros by leaving these values as text.'],
  empty: ['empty cell', 'empty cells', 'Filter for empty cells before filling gaps.'],
  repeats: ['repeat', 'repeats', 'Compare repeated values before removing rows.'],
};
watch(
  [() => props.scope, () => props.busy, stopped],
  async (_, before, cleanup) => {
    let current = true;
    cleanup(() => {
      current = false;
    });
    problem.value = '';
    // What was found before the stop stays on the screen.
    if (stopped.value && before[0] === props.scope) return;
    stopped.value = finished.value = false;
    reports.value = [];
    listed.value = {};
    total.value = row.value = 0;
    if (props.busy) return;
    try {
      const all = await audit(props.ask, (now, count, at) => {
        if (!current) return false;
        reports.value = now;
        total.value = count;
        row.value = at;
        return true;
      });
      if (current && all) finished.value = true;
    } catch (e) {
      if (current) problem.value = reason(e);
    }
  },
  { immediate: true },
);
const last = computed(() => reports.value.at(-1));
const findings = computed(() => reports.value.reduce((n, s) => n + s.done.filter(worth).length, 0));
const columnsOf = (s: SheetReport) => (everything.value ? s.done : s.done.filter(worth));
const shown = (s: SheetReport) => columnsOf(s).slice(0, listed.value[s.sheet] ?? STEP);
const letter = (c: ColumnReport) => columnName(c.column);
const short = (n: number | null) => (n ?? 0).toLocaleString(undefined, { maximumSignificantDigits: 12 });
const kinds = (c: ColumnReport) =>
  [
    c.text && `${c.text.toLocaleString()} text`,
    c.dates && plural(c.dates, 'date'),
    c.booleans && `${c.booleans.toLocaleString()} true or false`,
  ]
    .filter(Boolean)
    .join(' · ');
const go = (s: SheetReport, c: ColumnReport, at: number, tool?: string) =>
  emit('visit', sheetTarget(s.name, letter(c) + at), tool);
</script>

<template>
  <SidePanel size="sheet" title="Check workbook" @close="emit('close')">
    <div class="stack">
      <strong>{{ plural(sheets.length, 'sheet') }} · {{ sheets.filter((s) => s.hidden).length }} hidden</strong>
      <p v-for="notice in notices" :key="notice">{{ notice }}</p>
      <p v-if="scope.aside?.manual">Calculation is manual. Calculate before checking results.</p>
      <p>
        Every sheet is checked below its heading, with hidden rows and columns and your unsaved changes. Filters do not matter.
        Nothing is changed.
      </p>
      <p v-if="problem" role="alert">{{ problem }}</p>
      <p v-else-if="busy" role="status">Waiting for the sheet…</p>
      <template v-else-if="stopped">
        <strong role="status">Stopped. Only what is listed here was checked.</strong>
        <button class="btn" @click="stopped = false">Check again</button>
      </template>
      <template v-else-if="!finished">
        <p role="status">
          Checking{{ last ? ` “${last.name}”, sheet ${reports.length} of ${total}` : '' }}…
          {{ last ? plural(last.done.length, 'column') + ' done' : '' }}{{ row ? `, row ${row.toLocaleString()}` : '' }}
        </p>
        <button class="btn" @click="stopped = true">Stop checking</button>
      </template>
      <strong v-else role="status"
        >Checked the whole workbook. {{ findings ? plural(findings, 'column') + ' to look at.' : 'Nothing stood out.' }}</strong
      >
      <template v-if="reports.length">
        <label class="row"><input type="checkbox" v-model="everything" /> Show every column with its figures</label>
        <p class="hint">
          Repeats count exact values of the same type after the first. Counts of distinct values exclude blanks, errors and
          unconfirmed results.
        </p>
      </template>
      <details v-for="s in reports" :key="s.sheet" :open="s.sheet === sheet || reports.length === 1">
        <summary>
          <strong>{{ s.name }}</strong>{{ s.hidden ? ' · Hidden' : '' }} · {{ plural(s.rows, 'row') }} ·
          {{ s.done.filter(worth).length }} to look at
        </summary>
        <div class="stack">
          <p v-if="s.unread">This sheet could not be read, so it was not checked.</p>
          <p v-else-if="!s.rows">No rows below the heading.</p>
          <p v-if="s.protected">This sheet is protected.</p>
          <p v-if="s.hiddenRows">{{ plural(s.hiddenRows, 'hidden row') }} checked too.</p>
          <p v-if="s.rows && s.checkedColumns < s.columns">
            Columns A to {{ columnName(s.checkedColumns) }} of {{ s.columns.toLocaleString() }} are checked. The limit is
            100,000,000 cells for each sheet.
          </p>
          <p v-if="s.done.length && !columnsOf(s).length">Nothing stood out in {{ plural(s.done.length, 'column') }}.</p>
          <section v-for="c in shown(s)" :key="c.column" class="stack">
            <strong>{{ letter(c) }}{{ c.name ? ' · ' + c.name : '' }}{{ c.hidden ? ' · Hidden' : '' }}</strong>
            <p>
              {{ c.filled.toLocaleString() }} filled · {{ c.distinct.toLocaleString() }} distinct ·
              {{ plural(c.formulas, 'formula') }}
            </p>
            <p v-if="c.numbers">
              {{ plural(c.numbers, 'number') }} · {{ short(c.min) }} to {{ short(c.max) }} · average {{ short(c.average) }}
            </p>
            <p v-if="kinds(c)">{{ kinds(c) }}</p>
            <p v-if="c.text && c.numbers">Check why text and numbers share this column.</p>
            <template v-for="([one, many, suggestion], key) in labels" :key="key">
              <p v-if="c.found[key]">
                <button
                  class="btn"
                  :aria-label="`Go to ${s.name}, ${letter(c)}${c.found[key].row}`"
                  @click="go(s, c, c.found[key].row)"
                >
                  {{ letter(c) }}{{ c.found[key].row }}
                </button>
                {{ plural(c.found[key].count, one, many) }}. {{ suggestion }}
              </p>
            </template>
            <button v-if="c.found.spaces && editable" class="btn" @click="go(s, c, c.found.spaces.row, 'Clean')">
              Open Clean for column {{ letter(c) }}
            </button>
            <button
              v-if="c.found.empty || c.found.repeats"
              class="btn"
              @click="go(s, c, (c.found.empty ?? c.found.repeats)!.row, 'Filter')"
            >
              Filter column {{ letter(c) }}
            </button>
            <button v-if="c.found.doubtful" class="btn" @click="go(s, c, c.found.doubtful.row, 'Trace formula')">
              Trace {{ letter(c) }}{{ c.found.doubtful.row }}
            </button>
          </section>
          <button
            v-if="columnsOf(s).length > shown(s).length"
            class="btn"
            @click="listed = { ...listed, [s.sheet]: shown(s).length + STEP }"
          >
            Show more columns ({{ (columnsOf(s).length - shown(s).length).toLocaleString() }} left)
          </button>
        </div>
      </details>
    </div>
  </SidePanel>
</template>

<style scoped>
section,
details {
  padding-top: 12px;
  border-top: 1px solid var(--line);
}
summary {
  cursor: pointer;
}
summary + .stack {
  margin-top: 8px;
}
</style>
