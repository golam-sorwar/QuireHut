<script setup lang="ts">
/** Places a person marked while reading. Kept in the app's private folder, never in the PDF. */
import { computed, inject, onBeforeUnmount, ref, watch } from 'vue';
import { clearedPlaces, legacyChanges } from './lastPlace';
import type { FilePlaces } from '@/bindings/FilePlaces';
import type { ReadingPlace } from '@/bindings/ReadingPlace';
import AppIcon from '@/components/AppIcon.vue';
import { call } from '@/lib/bridge';
import { editorKey } from '@/lib/editor';
import { plural } from '@/lib/format';
import { report, settings } from '@/lib/store';

const ed = inject(editorKey)!;
const handle = computed(() => ed.tab.session?.session ?? ed.tab.file.handle),
  note = ref(''),
  list = ref<ReadingPlace[]>([]),
  legacy = ref<ReadingPlace[]>([]),
  loaded = ref(false),
  earlier = ref(0),
  review = ref<FilePlaces | null>(null),
  deleting = ref(false),
  failed = ref(false),
  temporary = ref(false),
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
onBeforeUnmount(() => {
  serial++;
});

function showCurrent(got: FilePlaces) {
  list.value = got.places.slice().sort((a, b) => a.page - b.page);
  earlier.value = got.earlier ?? 0;
}

function hideEarlier() {
  review.value = null;
  deleting.value = false;
}

async function load() {
  const token = ++serial;
  loaded.value = saving.value = failed.value = false;
  list.value = [];
  earlier.value = 0;
  hideEarlier();
  legacy.value = settings.keepRecents ? readLegacy() : [];
  if (!handle.value || !settings.keepRecents) {
    loaded.value = true;
    return;
  }
  try {
    const got = await call('filePlaces', { handle: handle.value });
    if (token !== serial) return;
    showCurrent(got);
    loaded.value = true;
  } catch (e) {
    if (token !== serial) return;
    failed.value = true;
    report(e);
  }
}

watch(
  [handle, () => settings.keepRecents, clearedPlaces],
  () => {
    note.value = '';
    temporary.value = false;
    void load();
  },
  { immediate: true },
);

// Replacing the original starts a new version with an empty edit history.
// An ordinary edit or undo only changes which page numbers are available.
watch(
  () => ed.tab.session?.version,
  () => {
    const session = ed.tab.session;
    if (session && !session.dirty && !session.undo && !session.redo && settings.keepRecents && !temporary.value) void load();
  },
);

async function request(send: (handle: string) => Promise<FilePlaces>, apply: (got: FilePlaces) => void) {
  if (!loaded.value || saving.value) return;
  const token = serial,
    target = handle.value;
  saving.value = true;
  try {
    const result = await send(target);
    if (token === serial && handle.value === target) apply(result);
  } catch (e) {
    if (token === serial) report(e);
  } finally {
    if (token === serial) saving.value = false;
  }
}

function showEarlier() {
  void request(
    (handle) => call('earlierPlaces', { handle }),
    (got) => {
      if (!got.id || !got.places.length) {
        void load();
        return;
      }
      review.value = got;
      earlier.value = got.places.length;
    },
  );
}

function resolveEarlier(keep: boolean) {
  const id = review.value?.id;
  if (!id) return;
  deleting.value = false;
  void request(
    (handle) => call('resolvePlaces', { handle, id, keep }),
    (got) => {
      showCurrent(got);
      hideEarlier();
    },
  );
}

const missing = (p: number) => !ed.info.value.pages[p];
const label = (p: number) => ed.info.value.pages[p]?.label ?? String(p + 1);
const markedPage = (p: number) => `Page ${label(p)}${missing(p) ? ' (missing)' : ''}`;

function persist(places: ReadingPlace[], action: 'add' | 'remove' | 'legacy') {
  if (!loaded.value || saving.value) return;
  const draft = note.value;
  function apply(saved?: FilePlaces) {
    if (saved?.places.length) temporary.value = !saved.id;
    if (action === 'legacy' && !saved?.id) return;
    if (saved) showCurrent(saved);
    else list.value = places;
    if (!earlier.value) hideEarlier();
    if (action === 'legacy') clearLegacyKey();
    if (action === 'add' && note.value === draft) note.value = '';
  }
  if (!handle.value || !settings.keepRecents) {
    apply();
    return;
  }
  void request((handle) => call('savePlaces', { handle, places: places.map(({ page, note }) => ({ page, note })) }), apply);
}

function add() {
  const page = ed.current.value,
    text = note.value.trim(),
    places = list.value.filter((p) => p.page !== page || p.note !== text);
  places.push({ page, note: text });
  persist(
    places.sort((a, b) => a.page - b.page),
    'add',
  );
}

function remove(i: number) {
  persist(
    list.value.filter((_, k) => k !== i),
    'remove',
  );
}

function keepLegacy() {
  if (incompatible.value) return;
  const merged = [...list.value];
  for (const item of legacy.value) {
    if (!merged.some((p) => p.page === item.page && p.note === item.note)) merged.push(item);
  }
  persist(
    merged.sort((a, b) => a.page - b.page),
    'legacy',
  );
}
</script>
<template>
  <section class="stack places" aria-label="My places">
    <div class="row">
      <h3 class="grow">My places</h3>
      <span class="hint">{{ plural(list.length, 'place') }}</span>
    </div>
    <div v-if="failed" class="stack" role="alert">
      <p>Saved notes couldn’t be read.</p>
      <button type="button" class="btn" @click="load">Try again</button>
    </div>
    <div v-if="earlier" class="review stack" role="region" aria-label="Previous version">
      <p>This file has changed. {{ plural(earlier, 'earlier note') }}.</p>
      <button
        type="button"
        class="link start"
        :disabled="saving"
        :aria-expanded="!!review"
        @click="review ? hideEarlier() : showEarlier()"
      >
        {{ review ? 'Hide them' : 'Show them' }}
      </button>
      <template v-if="review">
        <ul class="legacy-list" tabindex="0" aria-label="Notes from the previous version">
          <li v-for="(p, i) in review.places" :key="i">
            <strong>{{ markedPage(p.page) }}</strong><span v-if="p.note" class="muted"> · {{ p.note }}</span>
          </li>
        </ul>
        <button type="button" class="btn primary" :disabled="saving" @click="resolveEarlier(true)">Keep for this version</button>
        <button v-if="!deleting" type="button" class="btn" :disabled="saving" @click="deleting = true">Delete</button>
        <template v-else>
          <p role="alert">Delete these earlier notes? This can’t be undone.</p>
          <div class="row">
            <button type="button" class="btn grow" @click="deleting = false">Cancel</button>
            <button type="button" class="btn danger grow" :disabled="saving" @click="resolveEarlier(false)">
              Confirm delete
            </button>
          </div>
        </template>
      </template>
    </div>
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
        <button type="button" class="btn primary grow" :disabled="saving || incompatible || temporary" @click="keepLegacy">
          Keep
        </button>
        <button type="button" class="btn grow" :disabled="saving" @click="clearLegacyKey">Delete</button>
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
    <p v-else-if="temporary" class="hint">Notes for a temporary file stay only while this tab is open.</p>
    <ul v-if="list.length" class="list">
      <li v-for="(p, i) in list" :key="`${p.page}-${p.note}-${i}`">
        <button type="button" class="grow go" :disabled="missing(p.page)" @click="ed.goTo(p.page)">
          <strong>{{ markedPage(p.page) }}</strong>
          <span v-if="p.note" class="muted" :class="{ clip: !missing(p.page) }">{{ p.note }}</span>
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
    <p v-else-if="loaded" class="hint">Marked pages stay on this computer and are not saved in the PDF.</p>
  </section>
</template>
<style scoped>
.places {
  gap: 9px;
}
.legacy,
.review {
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
  overflow-wrap: anywhere;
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
  overflow-wrap: anywhere;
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
