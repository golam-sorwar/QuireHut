<script setup lang="ts">
/** Places a person marked while reading. Kept in the app's private folder, never in the PDF. */
import { computed, inject, ref, watch } from 'vue';
import { clearedPlaces, legacyChanges } from './lastPlace';
import type { ReadingPlace } from '@/bindings/ReadingPlace';
import AppIcon from '@/components/AppIcon.vue';
import { call } from '@/lib/bridge';
import { editorKey } from '@/lib/editor';
import { plural } from '@/lib/format';
import { report, settings } from '@/lib/store';

const ed = inject(editorKey)!;
const note = ref(''),
  list = ref<ReadingPlace[]>([]),
  legacy = ref<ReadingPlace[]>([]),
  loaded = ref(false),
  changed = ref(false),
  saving = ref(false);

const legacyKey = computed(() => `quirehut.reader:${ed.tab.file.name}`);

function readLegacy(): ReadingPlace[] {
  try {
    const raw = localStorage.getItem(legacyKey.value);
    if (!raw) return [];
    const found: unknown = JSON.parse(raw);
    if (!Array.isArray(found)) return [];
    return found
      .flatMap((x): ReadingPlace[] => {
        if (!x || typeof x !== 'object') return [];
        const page = (x as { page?: unknown }).page,
          text = (x as { note?: unknown }).note;
        return typeof page === 'number' && Number.isInteger(page) && page >= 0 && Number.isSafeInteger(page)
          ? [{ page, note: typeof text === 'string' ? text.trim().slice(0, 300) : '' }]
          : [];
      })
      .sort((a, b) => a.page - b.page);
  } catch {
    return [];
  }
}

function clearLegacyKey() {
  try {
    localStorage.removeItem(legacyKey.value);
  } catch {
    // Storage may be unavailable.
  }
  legacyChanges.value++;
  legacy.value = [];
}

const incompatible = computed(() => legacy.value.some((p) => p.page >= ed.info.value.pages.length));
// Resolving an old name in one tab also retires its offer in other tabs.
watch(legacyChanges, () => {
  legacy.value = settings.keepRecents ? readLegacy() : [];
});

let serial = 0;
async function load() {
  const token = ++serial;
  loaded.value = false;
  changed.value = false;
  list.value = [];
  note.value = '';
  legacy.value = settings.keepRecents ? readLegacy() : [];
  const handle = ed.tab.file.handle;
  if (!handle || !settings.keepRecents) {
    list.value = [];
    loaded.value = true;
    return;
  }
  try {
    const got = await call('filePlaces', { handle });
    if (token !== serial) return;
    const count = ed.info.value.pages.length;
    changed.value = got.status === 'changed';
    list.value = got.places.filter((p) => p.page >= 0 && p.page < count).sort((a, b) => a.page - b.page);
  } catch {
    if (token !== serial) return;
    list.value = [];
  } finally {
    if (token === serial) loaded.value = true;
  }
}

async function persist(places = list.value) {
  const handle = ed.tab.file.handle;
  if (!handle || !settings.keepRecents) return;
  try {
    saving.value = true;
    const saved = await call('savePlaces', { handle, places: places.map((p) => ({ page: p.page, note: p.note })) });
    return saved.id !== '';
  } catch (e) {
    report(e);
  } finally {
    saving.value = false;
  }
}

watch(
  [() => ed.tab.file.handle, () => settings.keepRecents, clearedPlaces],
  () => {
    void load();
  },
  { immediate: true },
);

watch(
  () => ed.info.value.pages.length,
  (count) => {
    const next = list.value.filter((p) => p.page < count);
    if (next.length !== list.value.length) {
      list.value = next;
      if (loaded.value) void persist();
    }
  },
);

const label = (p: number) => ed.info.value.pages[p]?.label ?? String(p + 1);

function add() {
  const page = ed.current.value,
    text = note.value.trim(),
    same = list.value.findIndex((p) => p.page === page && p.note === text);
  if (same >= 0) list.value = list.value.filter((_, i) => i !== same);
  list.value = [...list.value, { page, note: text }].sort((a, b) => a.page - b.page);
  note.value = '';
  void persist();
}

function remove(i: number) {
  list.value = list.value.filter((_, k) => k !== i);
  void persist();
}

async function keepLegacy() {
  if (incompatible.value) return;
  const token = serial;
  const merged = [...list.value];
  for (const item of legacy.value) {
    if (!merged.some((p) => p.page === item.page && p.note === item.note)) merged.push(item);
  }
  merged.sort((a, b) => a.page - b.page);
  if ((await persist(merged)) && token === serial) {
    list.value = merged;
    clearLegacyKey();
  }
}

function deleteLegacy() {
  clearLegacyKey();
}
</script>
<template>
  <section class="stack places" aria-label="My places">
    <div class="row">
      <h3 class="grow">My places</h3>
      <span class="hint">{{ plural(list.length, 'place') }}</span>
    </div>
    <p v-if="changed" class="hint">This file has changed. Earlier notes are kept separate.</p>
    <div v-if="legacy.length && loaded" class="legacy stack" role="region" aria-label="Earlier notes">
      <p>These notes may belong to another file with the same name.</p>
      <p v-if="incompatible">Some marked pages are missing here. Open the longer file to keep these notes.</p>
      <ul class="legacy-list">
        <li v-for="(p, i) in legacy" :key="`old-${p.page}-${i}`">
          <strong>Page {{ label(p.page) }}</strong
          ><span v-if="p.note" class="muted"> · {{ p.note }}</span>
        </li>
      </ul>
      <div class="row">
        <button type="button" class="btn primary grow" :disabled="saving || incompatible" @click="keepLegacy">Keep</button>
        <button type="button" class="btn grow" :disabled="saving" @click="deleteLegacy">Delete</button>
      </div>
    </div>
    <form class="stack" @submit.prevent="add">
      <label class="field">
        <span class="label">Note for page {{ label(ed.current.value) }}, optional</span>
        <input v-model="note" class="input" maxlength="300" placeholder="For example the part to read again" />
      </label>
      <button type="submit" class="btn" :disabled="!loaded || saving">
        <AppIcon name="star" :size="16" />Save page {{ label(ed.current.value) }}
      </button>
    </form>
    <p v-if="!settings.keepRecents" class="hint">History is turned off, so notes stay only while this tab is open.</p>
    <ul v-if="list.length" class="list">
      <li v-for="(p, i) in list" :key="`${p.page}-${p.note}-${i}`">
        <button type="button" class="grow go" @click="ed.goTo(p.page)">
          <strong>Page {{ label(p.page) }}</strong>
          <span v-if="p.note" class="clip muted">{{ p.note }}</span>
        </button>
        <button
          type="button"
          class="icon-btn"
          :aria-label="`Remove place on page ${label(p.page)}`"
          :disabled="saving"
          @click="remove(i)"
        >
          <AppIcon name="close" :size="15" />
        </button>
      </li>
    </ul>
    <p v-else class="hint">Marked pages stay on this computer and are not saved in the PDF.</p>
  </section>
</template>
<style scoped>
.places {
  gap: 9px;
}
.legacy {
  gap: 7px;
  padding: 9px 10px;
  border-radius: var(--r);
  border: 1px solid var(--line-strong);
  background: var(--sunken);
  font-size: 12.5px;
}
.legacy-list {
  display: grid;
  gap: 3px;
  max-height: 110px;
  overflow: auto;
}
.list {
  display: grid;
  gap: 3px;
  margin: 0 -5px;
}
.list li {
  display: flex;
  align-items: center;
  gap: 4px;
  border-radius: var(--r-s);
}
.list li:hover {
  background: var(--sunken);
}
.go {
  display: grid;
  gap: 1px;
  padding: 6px 7px;
  text-align: left;
  font-size: 13px;
}
.go strong {
  font-weight: 600;
}
.icon-btn {
  width: 26px;
  height: 26px;
  flex: none;
}
</style>
