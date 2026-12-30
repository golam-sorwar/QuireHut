<script setup lang="ts">
import { ref, shallowRef, watch } from 'vue';
import { limit, parse, type Branch } from '@/lib/studio/document';
import { operators, query } from '@/lib/studio/query';

const props = defineProps<{ rows: Branch[]; source: string }>();
const emit = defineEmits<{ close: []; copy: [text: string]; matches: [rows: Branch[]] }>();
const text = ref('$'),
  problem = ref(''),
  hits = shallowRef<Branch[]>(),
  builder = ref(false),
  key = ref(''),
  op = ref('=='),
  literal = ref('');

function clear() {
  hits.value = undefined;
  problem.value = '';
  emit('matches', []);
}
watch([text, key, op, literal, () => props.source, () => props.rows], clear, { flush: 'sync' });

function run(add = false) {
  clear();
  try {
    let expression = text.value;
    if (add) {
      const value = literal.value.trim();
      if (['object', 'array'].includes(parse(value).root.kind)) throw Error('Enter a number, quoted text, true, false or null.');
      const field = key.value ? '[' + JSON.stringify(key.value) + ']' : '';
      expression += `[?(@${field} ${op.value} ${value})]`;
    }
    const result = query(expression, props.rows, props.source);
    text.value = expression;
    builder.value = false;
    hits.value = result;
    emit('matches', result);
  } catch (e) {
    problem.value = e instanceof Error ? e.message : String(e);
  }
}

function copy() {
  const selected = hits.value;
  if (!selected) return;
  // Descendant matches can overlap. Bound the joined text before allocating it.
  if (selected.reduce((n, row) => n + row.end - row.start + 1, 1) > limit) {
    problem.value = 'Narrow the query to copy up to 2 MiB.';
    return;
  }
  const output = '[' + selected.map((row) => props.source.slice(row.start, row.end)).join(',') + ']';
  try {
    parse(output);
    emit('copy', output);
  } catch (e) {
    problem.value = e instanceof Error ? e.message : String(e);
  }
}
</script>

<template>
  <div class="bar query">
    <input v-model="text" class="expression" aria-label="JSONPath query" spellcheck="false" @keydown.enter.prevent="run()" />
    <button class="accent" @click="run()">Run</button>
    <button :aria-expanded="builder" @click="builder = !builder">Filter</button>
    <button @click="emit('close')">Close</button>
    <template v-if="builder">
      <span class="hint">Filter children of this path. Leave the field blank to compare each value.</span>
      <input v-model="key" maxlength="256" aria-label="Filter field" placeholder="Field, e.g. price" />
      <select v-model="op" aria-label="Filter operator">
        <option v-for="symbol in operators" :key="symbol">{{ symbol }}</option>
      </select>
      <input
        v-model="literal"
        maxlength="1024"
        aria-label="Filter JSON value"
        placeholder='10, "blue", true, null'
        @keydown.enter.prevent="run(true)"
      />
      <button :disabled="!literal.trim()" @click="run(true)">Add filter</button>
    </template>
    <span v-else-if="!hits" class="hint">JSONPath subset: $.items[0], $["name"], [*], $..id and [?(@.price &gt; 10)].</span>
    <template v-if="hits">
      <span role="status">{{ hits.length }} {{ hits.length === 1 ? 'match' : 'matches' }}</span>
      <button v-if="hits.length" @click="copy">Copy matches</button>
    </template>
    <span v-if="problem" role="alert">{{ problem }}</span>
  </div>
</template>

<style scoped>
.query {
  flex: none;
}
.expression {
  flex: 1 1 140px;
  min-width: 0;
}
.hint {
  flex-basis: 100%;
  color: var(--muted);
}
</style>
