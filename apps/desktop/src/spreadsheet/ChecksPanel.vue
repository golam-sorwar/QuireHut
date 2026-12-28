<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import SidePanel from '@/components/work/SidePanel.vue';
import type { Check } from './aside';
/** Decides what may be typed into the selected cells, and what is said when something else is typed. */
const props = defineProps<{ address: string; busy: boolean; check?: Check | null | undefined; newer?: boolean | undefined }>();
const emit = defineEmits<{ close: []; check: [step: Record<string, string>]; clear: [] }>();
const kinds = [
  ['words', 'A value from a list'],
  ['list', 'A value from other cells'],
  ['whole', 'A whole number'],
  ['decimal', 'A number'],
  ['date', 'A date'],
  ['textLength', 'A text of some length'],
] as const;
const ways = [
  ['between', 'between'],
  ['notBetween', 'not between'],
  ['greaterThanOrEqual', 'at least'],
  ['lessThanOrEqual', 'at most'],
  ['greaterThan', 'more than'],
  ['lessThan', 'less than'],
  ['equal', 'equal to'],
  ['notEqual', 'not equal to'],
] as const;
const kind = ref<string>('words'),
  how = ref<string>('between'),
  words = ref(''),
  cells = ref(''),
  from = ref(''),
  to = ref(''),
  message = ref('');
/** The cells that were selected when the person last changed something here. Nothing of it was sent yet. */
let typedAt: string | undefined;
const touch = () => (typedAt = props.address);
watch(
  () => props.check,
  (now) => {
    // What is known about the cells can arrive late. It never takes away what was typed for them meanwhile.
    if (!now || typedAt === props.address) return;
    typedAt = undefined;
    const listed = /^"(.*)"$/.exec(now.from);
    kind.value = now.kind === 'list' && listed ? 'words' : kinds.some(([k]) => k === now.kind) ? now.kind : 'words';
    how.value = ways.some(([w]) => w === now.how) ? now.how : 'between';
    words.value = listed ? listed[1]!.split(',').join('\n') : '';
    cells.value = now.kind === 'list' && !listed ? now.from.replaceAll('$', '') : '';
    // A date is kept as a number of days, which is not what a person would type.
    from.value = ['list', 'date'].includes(now.kind) ? '' : now.from;
    to.value = ['list', 'date'].includes(now.kind) ? '' : now.to;
    message.value = now.message;
  },
  { immediate: true },
);
const two = computed(() => how.value === 'between' || how.value === 'notBetween');
const type = computed(() => (kind.value === 'date' ? 'date' : 'number'));
function apply() {
  const bounds: Record<string, string> =
    kind.value === 'words' || kind.value === 'list'
      ? { from: kind.value === 'words' ? words.value : cells.value.trim() }
      : { how: how.value, from: String(from.value), ...(two.value ? { to: String(to.value) } : {}) };
  typedAt = undefined;
  emit('check', { kind: kind.value, ...bounds, message: message.value.trim() });
}
</script>
<template>
  <SidePanel size="sheet" title="Check typed values" @close="emit('close')">
    <form class="stack" @input="touch" @change="touch" @submit.prevent="apply">
      <strong>{{ address }}</strong>
      <label class="stack"
        >These cells take
        <select class="select" v-model="kind">
          <option v-for="[id, name] in kinds" :key="id" :value="id">{{ name }}</option>
        </select>
      </label>
      <label v-if="kind === 'words'" class="stack"
        >Values, one on each line<textarea class="input" rows="5" maxlength="255" required v-model="words" />
      </label>
      <label v-else-if="kind === 'list'" class="stack"
        >Cells with the values<input
          class="input"
          required
          placeholder="A2:A20"
          pattern="\s*\$?[A-Za-z]{1,3}\$?\d+(:\$?[A-Za-z]{1,3}\$?\d+)?\s*"
          v-model="cells"
        />
      </label>
      <template v-else>
        <select class="select" v-model="how" aria-label="Comparison">
          <option v-for="[id, name] in ways" :key="id" :value="id">{{ name }}</option>
        </select>
        <div class="row">
          <input
            class="input"
            :type="type"
            :step="kind === 'decimal' ? 'any' : 1"
            required
            v-model="from"
            :aria-label="two ? 'From' : 'Value'"
          />
          <template v-if="two"
            >and<input class="input" :type="type" :step="kind === 'decimal' ? 'any' : 1" required v-model="to" aria-label="To"
          /></template>
        </div>
      </template>
      <label class="stack"
        >What to say when it does not fit (optional)<textarea class="input" rows="2" maxlength="225" v-model="message" />
      </label>
      <p class="hint">Values that are in the cells already stay as they are.</p>
      <button class="btn primary" :disabled="busy"><AppIcon name="check" :size="16" />Check these cells</button>
      <p v-if="newer && !check" class="hint">
        This sheet has checks of a newer Excel that can’t be shown here. A new check takes the place of one in these cells.
      </p>
      <button v-if="check || newer" type="button" class="btn" :disabled="busy" @click="emit('clear')">
        <AppIcon name="trash" :size="16" />Remove the check
      </button>
    </form>
  </SidePanel>
</template>
