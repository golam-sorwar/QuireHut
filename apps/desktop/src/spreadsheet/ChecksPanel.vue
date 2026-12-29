<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import SidePanel from '@/components/work/SidePanel.vue';
import type { Check } from './aside';
import { fills } from './fills';
import { contrast } from './highlight';
/** Decides what may be typed into the selected cells, and what is said when something else is typed. */
const props = defineProps<{
  address: string;
  busy: boolean;
  check?: Check | null | undefined;
  newer?: boolean | undefined;
  /** Whether a list of words is what the person asked for. */
  list?: boolean | undefined;
}>();
const emit = defineEmits<{ close: []; check: [step: Record<string, string | string[]>]; clear: [] }>();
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
/** The colour of each word. A word keeps its colour while others are added or moved. */
const colours = ref<Record<string, string>>({});
const items = computed(() => [
  ...new Set(
    words.value
      .split(/\r?\n/)
      .map((w) => w.trim())
      .filter(Boolean),
  ),
]);
/** The colour that a word has, also one from another program. */
const paint = (word: string) => colours.value[word] ?? '';
const known = (colour: string) => fills.some(([, fill]) => fill === colour);
/** The cells that were selected when the person last changed something here. Nothing of it was sent yet. */
let typedAt: string | undefined;
const touch = () => (typedAt = props.address);
function colourAll() {
  touch();
  items.value.forEach((word, i) => (colours.value[word] ||= fills[i % fills.length]![1]));
}
watch(
  () => [props.check, props.list] as const,
  ([now, list], before) => {
    // What is known about the cells can arrive late. It never takes away what was typed for them meanwhile.
    if (typedAt !== undefined && list === before?.[1] && (!now || typedAt === props.address)) return;
    typedAt = undefined;
    colours.value = Object.fromEntries((now?.choices ?? []).flatMap((c) => (c.fill ? [[c.text, c.fill]] : [])));
    if (props.list && now?.kind !== 'list') {
      kind.value = 'words';
      words.value = '';
      return;
    }
    if (!now) return;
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
  const bounds: Record<string, string | string[]> =
    kind.value === 'words'
      ? { from: items.value.join('\n'), ...(items.value.some(paint) ? { colours: items.value.map(paint) } : {}) }
      : kind.value === 'list'
        ? { from: cells.value.trim() }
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
      <fieldset v-if="kind === 'words' && items.length" class="stack">
        <legend>Colours</legend>
        <label v-for="word in items" :key="word" class="row word">
          <span class="chip clip" :style="paint(word) && { background: paint(word), color: contrast(paint(word)) }">{{
            word
          }}</span>
          <select
            class="select"
            :aria-label="'Colour of ' + word"
            :value="paint(word)"
            @change="colours[word] = ($event.target as HTMLSelectElement).value"
          >
            <option value="">None</option>
            <option v-for="[name, fill] in fills" :key="fill" :value="fill">{{ name }}</option>
            <option v-if="paint(word) && !known(paint(word))" :value="paint(word)">Own colour</option>
          </select>
        </label>
        <button type="button" class="btn" :disabled="items.every(paint)" @click="colourAll">
          <AppIcon name="fill-colour" :size="16" />Give each value a colour
        </button>
      </fieldset>
      <label v-if="kind === 'list'" class="stack"
        >Cells with the values<input
          class="input"
          required
          placeholder="A2:A20"
          pattern="\s*\$?[A-Za-z]{1,3}\$?\d+(:\$?[A-Za-z]{1,3}\$?\d+)?\s*"
          v-model="cells"
        />
      </label>
      <template v-else-if="kind !== 'words'">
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
<style scoped>
fieldset {
  min-width: 0;
  margin: 0;
  padding: 0;
  border: 0;
}
legend {
  margin-bottom: 4px;
}
.word {
  justify-content: space-between;
}
.word .select {
  flex: none;
  width: 116px;
}
.chip {
  min-width: 0;
  padding: 2px 12px;
  border: 1px solid var(--line);
  border-radius: 999px;
}
</style>
