<script setup lang="ts">
import { computed, inject, nextTick, onBeforeUnmount, ref, watch } from 'vue';
import type { ReadingPlace } from '@/bindings/ReadingPlace';
import AppIcon from '@/components/AppIcon.vue';
import { call } from '@/lib/bridge';
import { editorKey } from '@/lib/editor';
import { clearedPlaces } from '@/editor/lastPlace';
import { plural } from '@/lib/format';
import { settings } from '@/lib/store';
import { marksFor } from './marks';

const emit = defineEmits<{ visible: [value: boolean] }>();
const ed = inject(editorKey)!;
const marks = marksFor(ed);
const places = marks.places;
const handle = computed(() => ed.tab.session.session);
const visible = ref(false);
const loading = ref(false);
const saving = ref(false);
const unavailable = ref('');
const error = ref('');
const notice = ref('');
const temporary = ref(false);
const earlier = ref(0);
const target = ref(0);
const activePage = ref(0);
const input = ref<HTMLTextAreaElement>();
const closeButton = ref<HTMLButtonElement>();
const draft = ref('');
const quote = ref('');
const legacy = ref<ReadingPlace[]>([]);
let previous: HTMLElement | null = null;
let version = 0;

const pageName = (page: number) => ed.info.value.pages[page]?.label || String(page + 1);
const valid = (page: number) => Number.isInteger(page) && page >= 0 && page < ed.info.value.pages.length;
const list = computed(() => places.value.filter((p) => p.note && valid(p.page)));
const trim = (text: string) => text.replace(/\s+/gu, ' ').trim();
const note = computed(() => [quote.value ? '“' + quote.value + '”' : '', trim(draft.value)].filter(Boolean).join(' '));
const length = computed(() => Array.from(note.value).length);
const canSave = computed(
  () =>
    !loading.value && !saving.value && !unavailable.value && valid(target.value) && !!trim(draft.value) && length.value <= 300,
);

// Earlier versions keyed notes by name. Don't assign them to a file automatically.
function readLegacy() {
  legacy.value = [];
  if (!settings.keepRecents) return;
  try {
    const found: unknown = JSON.parse(localStorage.getItem('quirehut.reader:' + ed.tab.file.name) ?? '[]');
    if (Array.isArray(found))
      legacy.value = found.filter(
        (p): p is ReadingPlace => !!p && valid(p.page) && typeof p.note === 'string' && !!p.note.trim(),
      );
  } catch {
    // Older browser storage may be unavailable.
  }
}

async function refresh() {
  if (saving.value) return;
  const token = ++version;
  readLegacy();
  unavailable.value = '';
  if (temporary.value) return;
  loading.value = true;
  try {
    const got = await call('filePlaces', { handle: handle.value });
    if (token !== version) return;
    // Notes of an earlier version are kept. The reading tools show them and ask what should happen to them.
    earlier.value = got.earlier ?? 0;
    if (got.status === 'missing') {
      places.value = [];
      unavailable.value = 'This file is missing. Open it again to see its notes.';
      return;
    }
    places.value = got.places;
  } catch {
    if (token !== version) return;
    places.value = [];
    unavailable.value = 'Could not read the notes. Check that the file is available and try again.';
  } finally {
    if (token === version) loading.value = false;
  }
}
watch(
  [handle, () => ed.tab.session.version, () => settings.keepRecents, clearedPlaces],
  (now, before) => {
    // Saving the file or clearing notes elsewhere reads them again and keeps the text being written.
    if (before && now[0] === before[0] && now[2] === before[2]) return void refresh();
    draft.value = quote.value = notice.value = error.value = '';
    places.value = [];
    temporary.value = !handle.value || !settings.keepRecents;
    loading.value = saving.value = false;
    void refresh();
  },
  { immediate: true },
);

function open(page?: number) {
  if (!visible.value && document.activeElement instanceof HTMLElement) previous = document.activeElement;
  const selection = page === undefined ? ed.selected.value : null;
  activePage.value = page ?? selection?.page ?? ed.current.value;
  if (!draft.value.trim()) {
    target.value = activePage.value;
    quote.value = Array.from(trim(selection?.text ?? ''))
      .slice(0, 200)
      .join('');
  }
  visible.value = true;
  emit('visible', true);
  error.value = notice.value = '';
  void refresh();
  void nextTick(() => {
    if (visible.value) (input.value ?? closeButton.value)?.focus();
  });
}

function close() {
  if (!visible.value) return;
  visible.value = false;
  emit('visible', false);
  if (previous?.isConnected) previous.focus();
  previous = null;
}
marks.open = open;
onBeforeUnmount(() => {
  version++;
  delete marks.open;
  places.value = [];
});
defineExpose({ open, close });

function jump(page: number) {
  activePage.value = page;
  if (!draft.value.trim()) {
    target.value = page;
    quote.value = '';
  }
  ed.goTo(page);
}
async function save() {
  if (!canSave.value) return;
  // Keep keyboard focus in this panel when the submit button becomes disabled.
  input.value?.focus();
  notice.value = error.value = '';
  // My places may have changed since this panel opened. Preserve its bookmarks,
  // notes and pages that the current preview cannot display.
  await refresh();
  if (!canSave.value) return;
  const item = { page: target.value, note: note.value };
  if (places.value.some((p) => p.page === item.page && p.note === item.note)) {
    notice.value = 'This note is already on this page.';
    return;
  }
  if (places.value.length >= 500) {
    error.value = 'This file has 500 saved places. Remove a place in My places to add another.';
    return;
  }
  const token = version;
  saving.value = true;
  try {
    const all = [...places.value, item].sort((a, b) => a.page - b.page);
    if (temporary.value) places.value = all;
    else {
      const result = await call('savePlaces', { handle: handle.value, places: all });
      if (token !== version) return;
      if (result.status === 'missing' || !result.places.some((p) => p.page === item.page && p.note === item.note))
        throw new Error();
      temporary.value = !result.id;
      places.value = result.places;
    }
    draft.value = quote.value = '';
    notice.value = temporary.value ? 'Added for this tab.' : 'Note saved.';
    target.value = activePage.value;
  } catch {
    if (token === version) error.value = 'Could not save this note. Your text is still here. Try again.';
  } finally {
    if (token === version) saving.value = false;
  }
}
</script>
<template>
  <aside v-if="visible" class="private-notes" aria-label="Private notes" @keydown.esc.stop="close">
    <header>
      <div class="top">
        <h2>Private notes</h2>
        <button ref="closeButton" class="icon-btn" type="button" aria-label="Close private notes" @click="close">
          <AppIcon name="close" :size="16" />
        </button>
      </div>
      <p class="hint">Private notes stay on this computer. They are not in the file.</p>
    </header>
    <div class="inside scroll">
      <p v-if="temporary" class="hint">
        {{ !settings.keepRecents ? 'History is off. ' : '' }}Notes stay only while this tab is open.
      </p>
      <p v-if="earlier && !temporary" class="hint">
        This file has changed. {{ plural(earlier, 'earlier note') }} can be reviewed under Read aloud and reading tools.
      </p>
      <template v-if="unavailable">
        <p role="alert">{{ unavailable }}</p>
        <button class="btn" type="button" @click="refresh">Try again</button>
      </template>
      <form v-if="!unavailable || draft" @submit.prevent="save">
        <label>
          <strong>Page {{ pageName(target) }}</strong>
          <textarea
            ref="input"
            v-model="draft"
            class="input selectable"
            rows="3"
            aria-label="Private note"
            placeholder="Write a note…"
            :readonly="saving || !!unavailable"
            @input="error = notice = ''"
          />
        </label>
        <blockquote v-if="quote">
          <button type="button" class="icon-btn" aria-label="Remove selected text" :disabled="saving" @click="quote = ''">
            <AppIcon name="close" :size="16" /></button
          >“{{ quote }}”
        </blockquote>
        <div class="actions">
          <span class="hint" :class="{ over: length > 300 }">{{ length }} / 300</span>
          <button type="submit" class="btn" :disabled="!canSave">{{ saving ? 'Saving…' : 'Save note' }}</button>
        </div>
        <p v-if="length > 300" role="alert">Shorten the note or remove the selected text to fit 300 characters.</p>
        <p v-if="error" role="alert">{{ error }}</p>
      </form>
      <p v-if="loading || notice" role="status" class="hint">{{ loading ? 'Loading notes…' : notice }}</p>
      <slot v-if="!unavailable && valid(activePage)" name="link" :page="activePage" />
      <ol v-if="list.length" aria-label="Saved private notes">
        <li v-for="(item, index) in list" :key="index">
          <button
            type="button"
            class="entry"
            :aria-current="activePage === item.page ? 'page' : undefined"
            @click="jump(item.page)"
          >
            <strong>Page {{ pageName(item.page) }}</strong>
            <span>{{ item.note }}</span>
          </button>
        </li>
      </ol>
      <p v-else-if="!loading && !unavailable" class="hint">No notes yet. Save a note to mark its page.</p>
      <details v-if="legacy.length">
        <summary>Older notes for this name</summary>
        <p class="hint">These notes may belong to another file with the same name. Review them in My places.</p>
        <p v-for="(item, index) in legacy" :key="index">Page {{ pageName(item.page) }} · {{ item.note }}</p>
      </details>
    </div>
  </aside>
</template>
<style scoped>
.private-notes {
  position: absolute;
  grid-row: 2/3;
  grid-column: 1/-1;
  inset: 0 0 0 auto;
  width: min(296px, 100%);
  z-index: 5;
  display: flex;
  flex-direction: column;
  min-height: 0;
  overflow-wrap: anywhere;
  border-left: 1px solid var(--line);
  background: var(--panel);
  font-size: 13px;
}
header,
.inside,
form,
ol,
label,
.entry,
details[open] {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
header,
.inside {
  padding: 12px 16px;
}
header {
  border-bottom: 1px solid var(--line);
}
.top,
.actions {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
h2 {
  font-size: 17px;
  font-weight: 600;
  letter-spacing: -0.02em;
}
.inside {
  min-height: 0;
  gap: 12px;
  overflow: auto;
}
textarea {
  width: 100%;
  min-height: 76px;
  resize: vertical;
  font: inherit;
}
blockquote {
  margin: 0;
  border-left: 3px solid var(--line-strong);
  padding: 4px 8px;
  color: var(--muted);
  font-size: 12px;
  white-space: pre-wrap;
}
blockquote button {
  float: right;
}
strong {
  font-weight: 600;
}
.entry {
  text-align: left;
  padding: 12px;
  width: 100%;
  border-radius: 9px;
  border: 1px solid var(--line);
  border-left: 3px solid var(--line-strong);
  background: var(--panel);
}
.entry:hover {
  background: var(--sunken);
}
.entry[aria-current] {
  border-left-color: var(--tint-ink);
  background: var(--tint);
}
ol {
  margin: 0;
  padding: 0;
  list-style: none;
}
[role='alert'],
.over {
  color: var(--warn);
}
summary {
  cursor: pointer;
  font-weight: 600;
}
@media (max-width: 1099px) {
  .private-notes {
    box-shadow: var(--shadow-2);
  }
}
@media print {
  .private-notes {
    display: none;
  }
}
</style>
