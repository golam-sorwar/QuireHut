<script setup lang="ts">
import { computed, ref, nextTick } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import type { IconName } from '@/lib/icons';
import { shelfOf, shelves, type Shelf } from '@/lib/navigate';
import {
  chooseAnother,
  currentOffer,
  manageFeatures,
  openSearched,
  openTool,
  saveSettings,
  settings,
  togglePin,
} from '@/lib/store';
import { catalogue, needsChoice, searchLabel } from '@/lib/search';
import { pdfSections, quickPdfTools, type Tool } from '@/lib/tools';
const query = ref('');
const chosen = ref<Shelf | null>(null);
const page = ref<HTMLElement>();
const icons: Record<Shelf, IconName> = {
  Studios: 'layers',
  PDF: 'page',
  Images: 'image',
  'Video Tools': 'video',
  'Audio Tools': 'audio',
  Automate: 'batch',
};
/** The studios with a colour of their own. The others take the shared green. */
const colours: Record<string, string> = { 'document-studio': 'document', notes: 'notes' };
const searching = computed(() => !!query.value.trim());
const matches = computed(() => catalogue(query.value));
const found = computed(() => matches.value.tools);
const everything = computed(() => catalogue('').tools);
const filled = computed(() =>
  shelves
    .map((name) => ({ name, list: everything.value.filter((t) => shelfOf(t.id, t.group) === name) }))
    .filter((s) => s.list.length),
);
interface Section {
  name: string;
  list: Tool[];
  /** Names alone, so that all tools can be seen together. */
  brief?: boolean;
}
const sections = computed<Section[]>(() => {
  if (searching.value)
    return [
      {
        name: found.value.length ? (matches.value.closest ? 'Closest tools' : 'Best matches') : 'Nothing found',
        list: found.value,
      },
    ];
  if (chosen.value === 'PDF') return pdfSections();
  if (chosen.value) return filled.value.filter((s) => s.name === chosen.value);
  return filled.value.map((s) => ({ ...s, list: s.name === 'PDF' ? quickPdfTools() : s.list, brief: true }));
});
/** The studios stand in a strip of their own above the columns. */
const rows = computed(() => {
  if (!sections.value[0]?.brief) return [{ look: 'full', list: sections.value }];
  return [
    { look: 'strip', list: sections.value.filter((s) => s.name === 'Studios') },
    { look: 'brief', list: sections.value.filter((s) => s.name !== 'Studios') },
  ];
});
/** A search looks everywhere, so choosing a place ends it. */
function choose(name: Shelf | null) {
  chosen.value = name;
  query.value = '';
  if (page.value) page.value.scrollTop = 0;
}
async function allPdfActions() {
  choose('PDF');
  await nextTick();
  page.value?.querySelector<HTMLElement>('.shelves h2')?.focus();
}
function toggleFavourite(id: string) {
  const favourites = settings.favourites.includes(id)
    ? settings.favourites.filter((x) => x !== id)
    : [...settings.favourites, id];
  void saveSettings({ favourites });
}
function firstResult() {
  if (needsChoice(query.value)) page.value?.querySelector<HTMLButtonElement>('.card')?.focus();
  else openFound((searching.value ? found.value[0]?.id : sections.value[0]?.list[0]?.id) ?? '');
}
function openFound(id: string) {
  if (searching.value) openSearched(query.value, id || undefined);
  else if (id) openTool(id);
}
</script>
<template>
  <div ref="page" class="tools scroll">
    <header>
      <div class="title">
        <h1>All tools</h1>
        <p class="muted">One free app for everyday files. Review changes before replacing or moving files.</p>
      </div>
      <label class="search"
        ><AppIcon name="search" :size="19" /><input
          v-model="query"
          class="input"
          type="search"
          placeholder="Search by what you want to do"
          aria-label="Search tools"
          @keydown.enter="
            if (!$event.isComposing) {
              $event.preventDefault();
              firstResult();
            }
          "
      /></label>
      <button type="button" class="btn" @click="manageFeatures()">Manage Features</button>
    </header>
    <section v-if="currentOffer" class="row offer">
      <p class="grow clip">Use current file {{ currentOffer.name }}</p>
      <button type="button" class="btn" @click="chooseAnother()">Choose another</button>
    </section>
    <div class="body">
      <div class="filters" role="group" aria-label="Filter tools">
        <button type="button" :aria-pressed="!searching && !chosen" @click="choose(null)">
          <AppIcon name="apps" :size="17" /><span>All</span><span class="count num">{{ everything.length }}</span>
        </button>
        <button
          v-for="s in filled"
          :key="s.name"
          type="button"
          :aria-pressed="!searching && chosen === s.name"
          @click="choose(s.name)"
        >
          <AppIcon :name="icons[s.name]" :size="17" /><span>{{ s.name }}</span
          ><span class="count num">{{ s.list.length }}</span>
        </button>
      </div>
      <div class="shelves">
        <p v-if="searching" class="sr" role="status">
          {{ found.length === 1 ? '1 tool' : `${found.length} tools` }} found in all categories
        </p>
        <div v-for="row in rows" :key="row.look" :class="row.look">
          <section v-for="s in row.list" :key="s.name">
            <h2 tabindex="-1">
              {{ s.name }}<span v-if="s.list.length" class="count num">{{ s.list.length }}</span>
            </h2>
            <p v-if="!s.list.length" class="muted">Try a simpler word, such as “shrink”, “join” or “scan”.</p>
            <ul v-else class="cards">
              <li v-for="t in s.list" :key="t.id" class="tool-item">
                <button type="button" class="card" :title="s.brief ? t.summary : undefined" @click="openFound(t.id)">
                  <span
                    class="ic"
                    :class="{ studio: s.name === 'Studios' }"
                    :data-studio="s.name === 'Studios' ? (colours[t.id] ?? '') : undefined"
                    ><AppIcon :name="t.icon" :size="s.brief ? 17 : 21" /></span
                  ><span class="grow"
                    ><strong>{{ searchLabel(query, t) }}</strong
                    ><span v-if="!s.brief">{{ t.summary }}</span></span
                  >
                </button>
                <span class="marks">
                  <button
                    type="button"
                    class="pin"
                    :aria-pressed="settings.pins.includes(t.id)"
                    :aria-label="`${settings.pins.includes(t.id) ? 'Unpin' : 'Pin'} ${t.name} ${settings.pins.includes(t.id) ? 'from' : 'to'} sidebar`"
                    :title="settings.pins.includes(t.id) ? 'Unpin from sidebar' : 'Pin to sidebar'"
                    @click="togglePin(t.id)"
                  >
                    <AppIcon name="pin" :size="15" />
                  </button>
                  <button
                    type="button"
                    class="star"
                    :aria-pressed="settings.favourites.includes(t.id)"
                    :aria-label="`${t.name} is a favourite`"
                    :title="settings.favourites.includes(t.id) ? 'Remove from Home favourites' : 'Show on Home as a favourite'"
                    @click="toggleFavourite(t.id)"
                  >
                    <AppIcon name="star" :size="15" />
                  </button>
                </span>
              </li>
            </ul>
            <button v-if="s.name === 'PDF'" type="button" class="link all-pdf" @click="allPdfActions">All PDF actions</button>
          </section>
        </div>
      </div>
    </div>
  </div>
</template>
<style scoped>
.tools {
  height: 100%;
  padding: 28px clamp(16px, 3vw, 40px) 40px;
  display: grid;
  gap: 22px;
  align-content: start;
  container-type: inline-size;
}
.tools > * {
  max-width: 1320px;
  width: 100%;
  margin: 0 auto;
}
header {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
}
.title {
  flex: 2 1 240px;
}
header p {
  margin-top: 4px;
  font-size: 13px;
}
.search {
  position: relative;
  flex: 1 1 220px;
  max-width: 380px;
}
.search svg {
  position: absolute;
  left: 13px;
  top: 11px;
  color: var(--faint);
}
.search .input {
  min-height: 40px;
  padding-left: 40px;
  border-radius: 12px;
}
header .btn {
  min-height: 40px;
  border-radius: 12px;
}
.offer {
  padding: 10px 14px;
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  background: var(--panel);
}

/* The places stay in sight beside the tools. */
.body {
  display: grid;
  grid-template-columns: 196px minmax(0, 1fr);
  gap: 24px;
  align-items: start;
}
.filters {
  position: sticky;
  top: 0;
  display: grid;
  gap: 2px;
}
.filters button {
  display: flex;
  align-items: center;
  gap: 10px;
  min-height: 34px;
  padding: 0 10px;
  border-radius: var(--r);
  color: var(--muted);
  font-size: 13px;
  text-align: left;
  transition:
    background var(--fast),
    color var(--fast);
}
.filters button > span:not(.count) {
  flex: 1;
}
.filters button:hover {
  background: color-mix(in srgb, var(--ink) 6%, transparent);
  color: var(--ink);
}
.filters button[aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
  font-weight: 600;
}
:root[data-theme='contrast'] .filters button[aria-pressed='true'] {
  box-shadow: inset 0 0 0 2px var(--ink);
}
.count {
  font-size: 12px;
  font-weight: 500;
  color: var(--faint);
}
.filters [aria-pressed='true'] .count {
  color: inherit;
}

.shelves {
  display: grid;
  gap: 16px;
  min-width: 0;
}
section {
  display: grid;
  gap: 10px;
  min-width: 0;
}
h2 {
  display: flex;
  align-items: baseline;
  gap: 8px;
  font-size: 14px;
}
.tool-item {
  position: relative;
  display: flex;
  align-items: center;
  min-width: 0;
}
.card {
  display: flex;
  flex: 1;
  align-items: center;
  min-width: 0;
  text-align: left;
}
/* The whole row opens the tool. */
.card::after {
  content: '';
  position: absolute;
  inset: 0;
  border-radius: inherit;
}
.card:focus-visible {
  outline: none;
}
.tool-item:has(.card:focus-visible) {
  outline: 2px solid var(--focus);
  outline-offset: 1px;
}
.ic {
  display: grid;
  place-items: center;
  flex: none;
  color: var(--action);
}
.grow {
  display: grid;
  gap: 1px;
}
strong {
  font-weight: 600;
  line-height: 1.35;
}
.grow span {
  color: var(--muted);
  font-size: 12.5px;
  line-height: 1.35;
}
.marks {
  position: relative;
  z-index: 1;
  display: flex;
  flex: none;
}
.marks button {
  display: grid;
  place-items: center;
  width: 26px;
  height: 26px;
  border-radius: 7px;
  color: var(--faint);
  transition:
    background var(--fast),
    color var(--fast);
}
.marks button:hover {
  background: var(--sunken);
  color: var(--ink);
}
.marks [aria-pressed='true'] svg {
  fill: currentColor;
}
.pin[aria-pressed='true'] {
  color: var(--action);
}
.star[aria-pressed='true'] {
  color: var(--warn);
}

/* One place, or what a search found: cards with a description. */
.full .cards {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(100%, 236px), 1fr));
  gap: 10px;
}
.full .tool-item {
  min-height: 68px;
  padding: 10px 6px 10px 12px;
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  background: var(--panel);
}
.full .tool-item,
.strip .tool-item {
  transition:
    border-color var(--fast),
    box-shadow var(--slow),
    translate var(--slow) var(--ease);
}
.full .tool-item:hover,
.strip .tool-item:hover {
  border-color: color-mix(in srgb, var(--action) 45%, var(--line));
  box-shadow: var(--shadow-2);
  translate: 0 -1px;
}
.full .card {
  gap: 12px;
}
.full .ic {
  width: 38px;
  height: 38px;
  border-radius: 11px;
  background: var(--tint);
}
.ic.studio {
  background: linear-gradient(140deg, var(--start), var(--end));
  color: #fff;
}
.full .marks,
.strip .marks {
  flex-direction: column;
}

/* The studios while everything is shown. */
.strip .cards {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(100%, 176px), 1fr));
  gap: 10px;
}
.strip .tool-item {
  min-height: 56px;
  padding: 0 4px 0 10px;
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  background: var(--panel);
}
.strip .card {
  gap: 10px;
}
.strip .ic {
  width: 34px;
  height: 34px;
  border-radius: 10px;
}
.strip strong {
  font-size: 13px;
}

/* Everything at once: names in columns. */
.brief {
  columns: 245px;
  column-gap: 12px;
}
.brief section {
  gap: 4px;
  margin-bottom: 12px;
  padding: 12px 8px 8px;
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  background: var(--panel);
  break-inside: avoid;
}
.all-pdf {
  justify-self: start;
  margin: 4px 8px;
}
.brief h2 {
  padding: 0 8px;
}
.brief .tool-item {
  min-height: 32px;
  padding: 0 4px 0 8px;
  border-radius: var(--r);
  transition: background var(--fast);
}
.brief .tool-item:hover {
  background: var(--tint);
}
.brief .card {
  gap: 10px;
}
/* Beside the marks a long name takes two lines, which fit in the same row. */
.brief strong {
  font-size: 13px;
  font-weight: 500;
  line-height: 1.2;
}
/* Out of the way until the row is pointed at or reached with the keyboard. A chosen mark stays. */
@media (hover: hover) {
  :is(.brief, .strip) .tool-item:not(:hover, :focus-within) .marks button:not([aria-pressed='true']) {
    width: 0;
    overflow: hidden;
    opacity: 0;
  }
}

@container (max-width: 700px) {
  .body {
    grid-template-columns: minmax(0, 1fr);
    gap: 16px;
  }
  .filters {
    position: static;
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .filters button {
    gap: 7px;
    min-height: 32px;
    border: 1px solid var(--line);
    background: var(--panel);
  }
  .filters button[aria-pressed='true'] {
    background: var(--tint);
  }
}
@media (max-width: 1000px) {
  .tools {
    padding: 22px 18px 32px;
  }
}
</style>
