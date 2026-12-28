<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import SidePanel from '@/components/work/SidePanel.vue';
import { columnName } from '@/components/grid/grid';
import { asCells, hows, meets, valueOf, type Area, type Found, type How } from './bigNumber';
import { area, colourful } from './figure';
import { reason } from './read';
import NumberTile from './NumberTile.vue';

/** One large number from the cells of the sheet. Excel has no such chart, so it goes into the sheet as cells. */
const props = defineProps<{
  /** The selected cells, such as B2:B9. */
  address: string;
  /** Changes with the rows and the cells. */
  scope: unknown;
  busy: boolean;
  /** Why the number can't be put into the sheet now. */
  why?: string;
  read: (
    areas: Area[],
    place?: [number, number],
  ) => Promise<{ figures: Found[]; free: [number, number]; taken?: boolean } | undefined>;
}>();
const emit = defineEmits<{ close: []; put: [place: [number, number], cells: ReturnType<typeof asCells>] }>();
const how = ref<How>(props.address.includes(':') ? 'sum' : 'cell'),
  cells = ref(props.address),
  name = ref(''),
  compare = ref(false),
  otherCells = ref(''),
  otherName = ref('');
const parse = (text: string): Area | undefined => {
  const a = area(text);
  return a && [a.firstRow, a.firstColumn, a.lastRow, a.lastColumn];
};
const first = computed(() => parse(cells.value)),
  second = computed(() => (compare.value ? parse(otherCells.value) : undefined));
const found = shallowRef<Found[]>([]),
  error = ref('');
let turn = 0;
watch(
  [() => props.scope, () => [first.value, second.value].join('/')],
  async () => {
    const own = ++turn;
    if (!first.value) return void (found.value = []);
    try {
      const answer = await props.read(second.value ? [first.value, second.value] : [first.value]);
      if (own === turn && answer) [found.value, error.value] = [answer.figures, ''];
    } catch (e) {
      if (own === turn) error.value = reason(e);
    }
  },
  { immediate: true },
);
onBeforeUnmount(() => ++turn);
const label = computed(() => name.value.trim() || `${hows.find(([h]) => h === how.value)![1]} of ${cells.value.toUpperCase()}`);
const otherLabel = computed(() => otherName.value.trim() || otherCells.value.toUpperCase());
const value = computed(() => (found.value[0] ? valueOf(found.value[0], how.value) : null));
const other = computed(() => (found.value[1] ? valueOf(found.value[1], how.value) : null));
const dates = computed(() => !!found.value[0]?.dates && how.value !== 'count');
const day = (n: number) => new Date(Date.UTC(1899, 11, 30) + Math.floor(n) * 86400000).toISOString().slice(0, 10);
const text = computed(() => {
  if (how.value === 'cell' && found.value[0]?.count === 1) return found.value[0].text;
  return dates.value && value.value != null ? day(value.value) : '';
});
const problem = computed(() => {
  if (!first.value) return 'Enter cells such as B2:B9.';
  if (how.value === 'cell' && (first.value[0] !== first.value[2] || first.value[1] !== first.value[3])) return 'Choose one cell.';
  if (compare.value && !second.value) return 'Enter the cells to compare with, such as C2:C9.';
  if (found.value[0] && value.value == null && !text.value) return 'These cells have no numbers for this.';
  return '';
});
const beside = ref(true),
  putting = ref(false);
async function put() {
  if (putting.value || props.busy || problem.value || !first.value || value.value == null) return;
  putting.value = true;
  error.value = '';
  try {
    if (found.value.some((f) => f.hidden))
      throw Error('Some of these cells are hidden, and a formula would count them too. Show them first.');
    const here = parse(props.address)!;
    let place: [number, number] = [here[0], here[1]];
    if (beside.value) {
      const answer = await props.read([]);
      if (!answer) return;
      place = answer.free;
    }
    const compared = compare.value && second.value && other.value != null && !dates.value;
    const room: Area = [place[0], place[1], place[0] + 3, place[1] + 1];
    if (meets(room, first.value) || (second.value && meets(room, second.value)))
      throw Error('The number can’t stand in its own cells. Choose another place.');
    const answer = await props.read([], place);
    if (!answer) return;
    if (answer.taken)
      throw Error(`${columnName(place[1])}${place[0]} and the cells below it are not empty. Select a free place.`);
    const tile = {
      how: how.value,
      name: label.value,
      area: first.value,
      value: value.value,
      date: dates.value,
      ...(compared ? { other: { name: otherLabel.value, area: second.value!, value: other.value! } } : {}),
    };
    emit('put', place, asCells(tile, ...place));
  } catch (e) {
    error.value = reason(e);
  } finally {
    putting.value = false;
  }
}
</script>
<template>
  <SidePanel size="chart" title="Large number" @close="emit('close')">
    <div class="stack">
      <div class="tile">
        <NumberTile
          :name="label"
          :value="value"
          :text="text"
          :other="compare && !dates ? { name: otherLabel || 'the other cells', value: other } : undefined"
          :accent="colourful[0]"
        />
      </div>
      <p v-if="problem || error" role="alert" class="hint">{{ error || problem }}</p>
      <label
        >Show<select v-model="how" class="input" aria-label="Show">
          <option v-for="[id, words] in hows" :key="id" :value="id">{{ words }}</option>
        </select></label
      >
      <div class="row">
        <label class="grow"
          >Cells<input v-model="cells" class="input" spellcheck="false" aria-label="Cells of the number"
        /></label>
        <button type="button" class="btn" @click="cells = address">Use selected</button>
      </div>
      <label
        >Name<input v-model="name" class="input" maxlength="80" :placeholder="label" aria-label="Name of the number"
      /></label>
      <label class="check"><input v-model="compare" type="checkbox" />Compare with other cells</label>
      <template v-if="compare">
        <div class="row">
          <label class="grow"
            >Other cells<input v-model="otherCells" class="input" spellcheck="false" aria-label="Cells to compare with"
          /></label>
          <button type="button" class="btn" @click="otherCells = address">Use selected</button>
        </div>
        <label
          >Their name<input
            v-model="otherName"
            class="input"
            maxlength="80"
            placeholder="Last year"
            aria-label="Name of the other cells"
        /></label>
      </template>
      <fieldset class="stack">
        <legend>Put it into the sheet</legend>
        <label class="check"><input v-model="beside" type="radio" :value="true" />Beside the table</label>
        <label class="check"><input v-model="beside" type="radio" :value="false" />At {{ address.split(':')[0] }}</label>
        <button type="button" class="btn primary" :disabled="busy || putting || !!why || !!problem || value == null" @click="put">
          <AppIcon name="plus" :size="16" />Put into the sheet
        </button>
        <p class="hint">
          {{ why || 'Excel has no chart of this kind. The number becomes cells with a formula, which follow the sheet.' }}
        </p>
      </fieldset>
    </div>
  </SidePanel>
</template>
<style scoped>
.tile {
  border: 1px solid var(--line);
  border-radius: 8px;
  padding: 8px;
}
.grow {
  flex: 1;
  min-width: 0;
}
.row {
  align-items: end;
}
fieldset {
  border: 0;
  border-top: 1px solid var(--line);
  margin: 8px 0 0;
  padding: 12px 0 0;
}
legend {
  float: left;
  font-weight: 600;
}
</style>
