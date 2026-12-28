<script setup lang="ts">
import { computed, ref } from 'vue';
import type { RunResult } from './runner';
/** How long the answers of a run took, in the order they were asked for. The table below holds every value. */
const props = defineProps<{ rows: readonly RunResult[] }>();
const most = 60;
const columns = computed(() => {
  // A long run shares columns, and each shows its slowest answer so that nothing slow is hidden.
  const size = Math.ceil(props.rows.length / most) || 1;
  return Array.from({ length: Math.ceil(props.rows.length / size) }, (_, i) => {
    const part = props.rows.slice(i * size, (i + 1) * size);
    return {
      from: i * size + 1,
      to: i * size + part.length,
      slowest: part.reduce((top, r) => Math.max(top, r.elapsed), 0),
      failed: part.filter((r) => !r.ok).length,
    };
  });
});
const slowest = computed(() => Math.max(1, ...columns.value.map((c) => c.slowest)));
const failed = computed(() => props.rows.filter((r) => !r.ok).length);
const over = ref(-1);
const words = (c: (typeof columns.value)[number]) =>
  (c.from === c.to ? 'Answer ' + c.from : 'Answers ' + c.from + '–' + c.to) +
  ' · ' +
  (c.from === c.to ? '' : 'slowest ') +
  c.slowest +
  ' ms' +
  (c.failed ? ' · ' + (c.from === c.to ? 'Failed' : c.failed + ' failed') : '');
</script>
<template>
  <figure>
    <figcaption>
      <strong>Time for each answer</strong>
      <span class="grow" />
      <template v-if="failed">
        <span class="key"><i />Passed</span><span class="key bad"><i />× Failed</span>
      </template>
    </figcaption>
    <div
      class="plot"
      role="img"
      :aria-label="
        rows.length + ' answers, the slowest took ' + slowest + ' ms and ' + failed + ' failed. The table has each value.'
      "
      @pointerleave="over = -1"
    >
      <span
        v-for="(column, i) in columns"
        :key="i"
        class="column"
        :class="{ bad: column.failed, over: over === i }"
        @pointerenter="over = i"
      >
        <em v-if="column.failed">×</em><i :style="{ height: Math.max(2, (column.slowest / slowest) * 64) + 'px' }" />
      </span>
      <span
        v-if="columns[over]"
        class="tip"
        :style="{ left: ((over + 0.5) / columns.length) * 100 + '%', translate: -((over + 0.5) / columns.length) * 100 + '%' }"
        >{{ words(columns[over]!) }}</span
      >
    </div>
  </figure>
</template>
<style scoped>
figure {
  --passed: var(--api-blue);
  --failed: var(--danger);
  margin: 0;
  max-width: 760px;
}
/* Filled shapes need deeper colours than text on a dark ground. */
[data-theme='dark'] figure {
  --passed: #5b8def;
  --failed: #e2594d;
}
figcaption {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 4px 12px;
  margin-bottom: 8px;
}
.grow {
  flex: 1;
}
.key {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 12px;
}
.key i {
  width: 8px;
  height: 8px;
  background: var(--passed);
  border-radius: 2px;
}
.plot {
  position: relative;
  display: flex;
  align-items: flex-end;
  height: 84px;
  border-bottom: 1px solid var(--line);
}
.column {
  display: flex;
  flex: 0 1 24px;
  flex-direction: column;
  justify-content: flex-end;
  align-items: center;
  height: 100%;
  min-width: 0;
  padding: 0 1px;
}
.column i {
  width: 100%;
  max-width: 14px;
  background: var(--passed);
  border-radius: 4px 4px 0 0;
}
.column em {
  color: var(--danger);
  font: 700 12px/14px var(--sans, sans-serif);
}
.key.bad i,
.column.bad i {
  background: var(--failed);
}
.column.over {
  background: var(--sunken);
}
.tip {
  position: absolute;
  bottom: calc(100% + 4px);
  z-index: 1;
  padding: 4px 8px;
  color: var(--ink);
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  box-shadow: var(--shadow-2);
  font-size: 12px;
  white-space: nowrap;
  pointer-events: none;
}
</style>
