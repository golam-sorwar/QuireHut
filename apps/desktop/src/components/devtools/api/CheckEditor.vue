<script setup lang="ts">
import { computed, nextTick, ref } from 'vue';
import type { ApiProject } from '@/bindings/ApiProject';
import AppIcon from '@/components/AppIcon.vue';
import { checksOf, kinds, strayChecks, strayWords } from './checks';
const props = defineProps<{ project: ApiProject; index: number; capture: boolean }>();
const rules = ref<HTMLElement>();
const request = computed(() => props.project.requests[props.index]!);
const list = computed(() => request.value.checks ?? []);
const stray = computed(() => strayWords(props.project));
function adopt() {
  checksOf(request.value).push(...strayChecks(props.project));
  props.project.checks = undefined;
}
const shown = computed(() =>
  list.value.map((check, index) => ({ check, index })).filter(({ check }) => (check.kind === 'capture') === props.capture),
);
const options = Object.entries(kinds).filter(([key]) => key !== 'capture');
async function add() {
  checksOf(request.value).push(
    props.capture ? { kind: 'capture', field: '', value: '' } : { kind: 'status', field: '', value: '200' },
  );
  await nextTick();
  rules.value?.querySelector<HTMLElement>('.rule:last-child :is(input, select)')?.focus();
}
</script>
<template>
  <div class="stack">
    <strong>{{ capture ? 'After the answer' : 'Check this answer' }}</strong>
    <p class="hint">
      {{
        capture
          ? 'Keep ordinary values in this session. Use a variable in a later request.'
          : 'Use dots for nested fields, such as orders.0.id, and ["a.b"] for a name with a dot. Leave the field blank for the whole answer.'
      }}
    </p>
    <div ref="rules" class="stack" v-if="shown.length">
      <div v-for="({ check, index }, i) in shown" :key="index" class="rule">
        <template v-if="capture">
          Keep
          <input
            class="input field"
            v-model="check.field"
            placeholder="id"
            :aria-label="'Response field ' + (i + 1)"
            autocomplete="off"
            spellcheck="false"
          />
          as
          <span class="variable"
            >&#123;&#123;<input
              v-model="check.value"
              placeholder="student"
              maxlength="128"
              :aria-label="'Keep as ' + (i + 1)"
              autocomplete="off"
              spellcheck="false"
            />&#125;&#125;</span
          >
          for the next requests
        </template>
        <template v-else>
          <select
            class="select"
            v-model="check.kind"
            :aria-label="'Check ' + (i + 1)"
            @change="
              check.field = '';
              check.value = check.kind === 'kind' ? 'string' : '';
            "
          >
            <option v-for="[key, name] in options" :key="key" :value="key">{{ name }}</option>
          </select>
          <input
            v-if="!['status', 'time'].includes(check.kind)"
            class="input"
            v-model="check.field"
            :placeholder="check.kind === 'header' ? 'Header name' : 'Field'"
            :aria-label="'Check field ' + (i + 1)"
            autocomplete="off"
            spellcheck="false"
          />
          <select v-if="check.kind === 'kind'" class="select" v-model="check.value" :aria-label="'Check value ' + (i + 1)">
            <option v-for="kind in ['number', 'string', 'boolean', 'array', 'object', 'null']" :key="kind">{{ kind }}</option>
          </select>
          <textarea
            v-else-if="check.kind === 'schema'"
            class="input"
            v-model="check.value"
            :aria-label="'JSON schema ' + (i + 1)"
            placeholder='{"type":"object","required":["id"]}'
            maxlength="65536"
            rows="3"
            spellcheck="false"
          ></textarea>
          <input
            v-else-if="check.kind !== 'exists'"
            class="input"
            v-model="check.value"
            placeholder="Value"
            :aria-label="'Check value ' + (i + 1)"
            autocomplete="off"
          />
        </template>
        <button class="btn quiet" type="button" :aria-label="'Remove step ' + (i + 1)" @click="list.splice(index, 1)">
          <AppIcon name="trash" :size="16" />
        </button>
      </div>
    </div>
    <div>
      <button class="btn" type="button" @click="add">
        <AppIcon name="plus" :size="16" />{{ capture ? 'Use this value later' : 'Add check' }}
      </button>
    </div>
    <div v-if="stray && !capture" class="rule" role="group" aria-label="Checks without a request">
      <span class="hint">{{ stray }}. They came with an older project and stay in it until you choose.</span>
      <button class="btn" type="button" @click="adopt">Add them to this request</button>
      <button class="btn quiet" type="button" @click="project.checks = undefined">Remove them</button>
    </div>
  </div>
</template>
<style scoped>
.rule {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.input,
.select {
  flex: 1 1 88px;
  min-width: 0;
  width: 0;
}
.select {
  flex-basis: 160px;
}
textarea.input {
  flex-basis: 100%;
}
.field,
.variable {
  font-family: monospace;
  font-size: 13px;
  border-radius: 8px;
  max-width: 170px;
}
.variable {
  display: flex;
  align-items: center;
  gap: 2px;
  color: var(--api-ink);
  background: var(--api-soft);
  padding: 4px 8px;
  border: 1px solid var(--line);
}
.variable input {
  width: 9ch;
  background: transparent;
  color: inherit;
  border: 0;
  text-align: center;
  padding: 2px;
}
.variable input::placeholder {
  color: inherit;
  opacity: 0.8;
}
</style>
