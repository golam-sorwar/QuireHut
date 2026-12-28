<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue';
import { useWiki, type LinkedNote } from './wiki';
import AppIcon from '@/components/AppIcon.vue';
import { call } from '@/lib/bridge';
import { nameOf, problem } from '../notebook';
import { openLinked } from '../jump';
import { decodeLink, label, type Place } from './place';
import LinkedTable from './LinkedTable.vue';
import { kept } from './firstPage';
import { picture } from './previews';

const props = defineProps<LinkedNote & { /** Notes are offered at the cursor instead. */ quiet?: boolean }>();
const emit = defineEmits<{ links: [links: string[]]; focus: []; open: [id: string]; text: [handle: string] }>();
const { targets, sources, matches, selected, select, key, pick } = useWiki(
  props,
  (links) => emit('links', links),
  () => emit('focus'),
);
const listId = `note-link-choices-${crypto.randomUUID().slice(0, 8)}`;
const activeOptionId = computed(() => (matches.value.length ? `${listId}-option-${selected.value}` : undefined));
defineExpose({ key, pick, listId, activeOptionId });
const places = computed(() =>
  props.note.links.flatMap((raw, index) => {
    const place = decodeLink(raw);
    return place ? [{ raw, index, place }] : [];
  }),
);
const busy = ref(false),
  error = ref(''),
  repair = ref(-1);
let serial = 0;
function reset() {
  serial++;
  busy.value = false;
  repair.value = -1;
  error.value = '';
}
watch(() => props.note.id, reset);
onBeforeUnmount(reset);

async function visit(index: number, raw: string, place: Place, find = false) {
  if (busy.value) return;
  reset();
  const mine = serial;
  const current = () => serial === mine && props.note.links[index] === raw;
  busy.value = true;
  try {
    if (!(await props.save())) return;
    await nextTick();
    if (!current()) return;
    const status = await call(find ? 'findPlace' : 'placeStatus', { id: place.id });
    if (!current()) return;
    if (status === 'found') await openLinked(place, props.note.id);
    else {
      repair.value = index;
      error.value =
        status === 'missing'
          ? place.name + ' was moved or deleted.'
          : place.name + ' has changed. Choose the original file to open this link.';
    }
  } catch (e) {
    if (current()) error.value = problem(e);
  } finally {
    if (mine === serial) busy.value = false;
  }
}
/** Files whose words can stand in a note. A place inside a file only leads there. */
const readable = (p: Place) =>
  !p.page && !p.cells && !p.quote && !p.request && /\.(?:pdf|docx|xlsx|xlsm|ods|csv|tsv|pptx|html?|txt)$/i.test(p.name);
async function putText(raw: string, place: Place) {
  if (busy.value) return;
  reset();
  const mine = serial;
  busy.value = true;
  try {
    const file = await call('openPlace', { id: place.id });
    if (serial === mine && props.note.links.includes(raw)) emit('text', file.handle);
  } catch (e) {
    if (serial === mine) error.value = problem(e);
  } finally {
    if (serial === mine) busy.value = false;
  }
}
function replace(index: number, raw: string, place: Place) {
  if (props.note.links[index] !== raw) return;
  const next = JSON.stringify({ version: 1, ...place });
  if (!decodeLink(next)) {
    error.value = 'This table is too large to link.';
    return;
  }
  const links = props.note.links.slice();
  links[index] = next;
  emit('links', links);
  void nextTick().then(() => props.save());
}
function remove(index: number, raw: string) {
  if (props.note.links[index] !== raw) return;
  reset();
  emit(
    'links',
    props.note.links.filter((_, i) => i !== index),
  );
}
</script>
<template>
  <section v-if="matches.length && !quiet" class="linked choices" :aria-labelledby="listId + '-label'">
    <h3 :id="listId + '-label'">Link to another note</h3>
    <div
      :id="listId"
      role="listbox"
      :aria-labelledby="listId + '-label'"
      :aria-activedescendant="activeOptionId"
      class="choices-list"
    >
      <button
        v-for="(item, i) in matches"
        :id="`${listId}-option-${i}`"
        :key="item.id"
        type="button"
        role="option"
        class="row related"
        :aria-selected="selected === i"
        @mousedown.prevent
        @click="select(item)"
      >
        <AppIcon name="note" :size="16" /><strong class="clip">{{ nameOf(item) }}</strong>
        <span class="muted clip">{{ item.text }}</span>
      </button>
    </div>
  </section>
  <section v-if="places.length" class="linked" aria-label="Linked places" :aria-busy="busy">
    <h3>Linked places</h3>
    <div v-for="{ place, index, raw } of places" :key="index">
      <button type="button" class="card" :aria-label="label(place)" @click="visit(index, raw, place)" :disabled="busy">
        <img v-if="picture(place)?.image ?? kept(place)" :src="picture(place)?.image ?? kept(place)" alt="" />
        <span v-else-if="picture(place)?.rows" class="sample" aria-hidden="true">
          <span v-for="(row, i) of picture(place)!.rows" :key="i"
            ><span v-for="(value, j) of row" :key="j" class="clip">{{ value }}</span></span
          >
        </span>
        <AppIcon v-else :name="place.cells ? 'table' : 'doc'" :size="24" />
        <span class="summary">
          <strong>{{ label(place) }}</strong>
          <span class="muted" v-if="place.quote">“{{ place.quote }}”</span>
          <span class="muted" v-else-if="place.cells">{{
            place.cells.includes(':') ? 'Opens the selected range' : 'Opens the sheet at this cell'
          }}</span>
          <span class="muted" v-else-if="place.pages">{{ place.pages === 1 ? '1 page' : place.pages + ' pages' }}</span>
        </span>
        <span class="btn">Open</span>
      </button>
      <button v-if="readable(place)" type="button" class="btn quiet" :disabled="busy" @click="putText(raw, place)">
        Put the text in the note
      </button>
      <LinkedTable v-if="place.table" :key="place.key" :place="place" :save="props.save" @apply="replace(index, raw, $event)" />
      <div v-if="repair === index" role="alert" class="row wrap repair">
        <p>{{ error }}</p>
        <button class="btn" type="button" :disabled="busy" @click="visit(index, raw, place, true)">Find the file</button>
        <button class="btn quiet" type="button" :disabled="busy" @click="remove(index, raw)">
          Keep the note without the link
        </button>
      </div>
    </div>
    <p v-if="error && repair === -1" role="alert">{{ error }}</p>
  </section>
  <template
    v-for="section in [
      { name: 'Linked notes', items: targets },
      { name: 'Linked from', items: sources },
    ]"
    :key="section.name"
  >
    <section v-if="section.items.length" class="linked" :aria-label="section.name">
      <h3>{{ section.name }}</h3>
      <button
        v-for="item in section.items"
        :key="item.id"
        class="row related"
        type="button"
        :aria-label="nameOf(item)"
        @click="emit('open', item.id)"
      >
        <AppIcon name="note" :size="16" /><strong class="clip">{{ nameOf(item) }}</strong
        ><span class="muted clip">{{ item.text }}</span>
      </button>
    </section>
  </template>
</template>
<style scoped>
.linked {
  width: min(calc(100% - 48px), 660px);
  margin: 8px 24px;
  display: grid;
  gap: 12px;
  max-height: 220px;
  overflow: auto;
  flex: none;
}
h3 {
  font-size: 14px;
}
.choices {
  gap: 4px;
}
.choices-list {
  display: grid;
  gap: 4px;
}
.related {
  padding: 4px;
  gap: 8px;
  font-size: 13px;
  border-radius: 6px;
  outline-offset: -2px;
  min-width: 0;
  color: var(--ink);
  text-align: left;
}
.related strong {
  max-width: 65%;
  font-weight: 500;
}
.related .muted {
  margin-left: auto;
}
.related:hover,
.related[aria-current='true'],
.related[aria-selected='true'] {
  background: var(--tint);
}
.related svg {
  flex: none;
}
.card {
  display: flex;
  align-items: center;
  text-align: left;
  gap: 16px;
  border: 1px solid var(--line);
  border-radius: 14px;
  padding: 12px;
  width: 100%;
  font-size: 13px;
  background: var(--panel);
  color: var(--ink);
  outline-offset: -3px;
}
.card:hover {
  background: var(--tint);
}
.summary {
  flex: 1;
  min-width: 0;
  display: grid;
  gap: 4px;
  overflow-wrap: anywhere;
}
.summary .muted {
  display: -webkit-box;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
  overflow: hidden;
}
.repair {
  padding: 8px 0;
}
.repair p {
  flex-basis: 100%;
  overflow-wrap: anywhere;
}
img,
.sample {
  max-width: 28%;
  border-radius: 6px;
  border: 1px solid var(--line);
}
img {
  height: 72px;
  object-fit: contain;
}
.sample {
  width: 124px;
  overflow: hidden;
  font-size: 12px;
}
.sample > span {
  display: flex;
}
.sample > span:first-child {
  background: var(--tint);
}
.sample > span > span {
  padding: 4px;
  flex: 1;
  min-width: 0;
}
@media (max-width: 750px) {
  .card {
    gap: 8px;
  }
}
</style>
