<script setup lang="ts">
import { computed, nextTick, ref, shallowRef, watch } from 'vue';
import type { HistoryItem } from '@/bindings/HistoryItem';
import { noun, type Command } from '@/lib/commands';
import { settingsAt } from '@/lib/components';
import { featuredStudios, findAnything, needsChoice, searchLabel, type SearchRow } from '@/lib/search';
import { combo, label } from '@/lib/shortcuts';
import {
  actions,
  active,
  capabilities,
  history,
  offeredFiles,
  openCommand,
  manageFeatures,
  openReminder,
  openSearched,
  palette,
  reopen,
  settings,
  show,
  type Action,
} from '@/lib/store';
import { searchStudios, type StudioEntry } from '@/lib/studioSearch';
import { homeTools, suited, type Tool } from '@/lib/tools';
import { openUpdates } from '@/lib/updates';
import { nameOf, notebook, type NoteList } from '@/notes/notebook';
import AppIcon from './AppIcon.vue';
import ModalDialog from './ModalDialog.vue';
const query = ref(''),
  at = ref(0);
const searched = computed(() => findAnything(query.value, capabilities.value?.ocrLanguages ?? [], settings.ocrLanguages));
type Row =
  | SearchRow
  | { key: string; action: Action }
  | { key: string; studio: StudioEntry }
  | { key: string; recent: HistoryItem }
  | { key: string; noteId: string; title: string };
const studios = shallowRef<StudioEntry[]>([]);
watch(query, async (q, _, cleanup) => {
  studios.value = [];
  const search = new AbortController();
  cleanup(() => search.abort());
  const hits = await searchStudios(q, search.signal);
  if (!search.signal.aborted) studios.value = hits;
});

// Consent and titles last only until the palette closes. Do not read the notebook on an empty search.
const includeNotes = ref(false),
  notes = shallowRef<Row[]>([]),
  noteStatus = ref('');
watch([query, includeNotes], ([text, include], _, cleanup) => {
  notes.value = [];
  noteStatus.value = '';
  const q = text.trim();
  if (!include || !q) return;
  if (q.length > 512) {
    noteStatus.value = 'Use a shorter search for notes.';
    return;
  }
  noteStatus.value = 'Searching notes…';
  let current = true;
  const timer = setTimeout(async () => {
    try {
      const result = await notebook<NoteList | null>({ act: 'search', query: q });
      if (!current) return;
      if (!result) {
        noteStatus.value = 'Choose a notebook in Notes & Reminders to search notes.';
        return;
      }
      notes.value = result.notes.slice(0, 5).map((n) => ({ key: `note-${n.id}`, noteId: n.id, title: nameOf(n) }));
      noteStatus.value = result.unread
        ? 'Some notes could not be read.'
        : result.notes.length > 5
          ? 'Showing the first five notes. Type more to narrow the search.'
          : '';
    } catch {
      if (current) noteStatus.value = 'Could not search notes. Check the folder in Notes & Reminders.';
    }
  }, 200);
  cleanup(() => {
    current = false;
    clearTimeout(timer);
  });
});
/** The document in front is what a request about it means, with its unsaved changes. */
const present = computed(() => {
  const t = active.value;
  return t.kind === 'document'
    ? [{ handle: t.session.session, revision: '', name: t.file.name, bytes: t.session.bytes, info: t.session.info, error: null }]
    : t.kind === 'tool'
      ? t.files
      : offeredFiles();
});
const filesFor = (c: Command) => present.value.filter((f) => f.info?.type === c.kind);
const scope = (c: Command) => {
  const f = filesFor(c);
  return f.length ? (f.length === 1 ? f[0]!.name : `${f.length} files`) : `${noun[c.kind]} you choose next`;
};
const groups = computed(() => {
  const groups: { name: string; rows: Row[]; start: number }[] = [];
  let start = 0;
  function add(name: string, rows: Row[]) {
    if (!rows.length) return;
    groups.push({ name, rows, start });
    start += rows.length;
  }
  const typed = query.value.trim().toLowerCase();
  const words = typed.split(/\s+/);
  const matches = (s: string) => {
    const text = s.toLowerCase();
    return words.every((word) => text.includes(word));
  };
  const own = (actions.get(active.value.id) ?? [])
    .filter((a) => matches(`${a.label} ${a.words ?? ''}`))
    .slice(0, typed ? 8 : 3)
    .map((action, i) => ({ key: `do-${i}`, action }));
  const recent = settings.keepRecents
    ? history.value
        .filter((h) => h.file && matches(h.name))
        .slice(0, typed ? 5 : 3)
        .map((recent) => ({ key: `recent-${recent.id}`, recent }))
    : [];
  const here = `In ${active.value.title}`;
  if (!typed) {
    add(here, own);
    const file = present.value[0];
    const related = file ? suited(file).slice(0, 3) : [];
    const toolRow = (tool: Tool) => ({ key: tool.id, tool });
    if (file) add(`For ${file.name}`, related.map(toolRow));
    add('Recent files', recent);
    const featured = featuredStudios().filter((t) => !related.includes(t));
    add('Studios', featured.map(toolRow));
    const home = homeTools(settings.favourites, settings.homeSet);
    const shown = new Set([...related, ...featured]);
    add(
      'Tools',
      [...home.chosen, ...home.popular]
        .filter((tool) => !shown.has(tool))
        .slice(0, 5)
        .map(toolRow),
    );
    return groups;
  }
  const list = searched.value.rows.slice(0, 9);
  const first = list[0];
  const named =
    first && ('place' in first || ('tool' in first && (first.phrase || first.tool.name.toLowerCase().startsWith(typed))));
  if (!named) add(here, own);
  const shown = new Set(list.flatMap((r) => ('tool' in r ? [(r.phrase ?? r.tool.name).toLowerCase()] : [])));
  const extra = studios.value
    .filter((s) => !shown.has(s.name.toLowerCase()))
    .slice(0, 5)
    .map((studio) => ({ key: `studio-${studio.id}`, studio }));
  // Delayed studio matches never replace the first match on Enter.
  add(searched.value.closest ? 'Closest tools' : 'Tools and studios', [...list.slice(0, 1), ...extra, ...list.slice(1)]);
  if (named) add(here, own);
  add('Recent files', recent);
  add('Notes', notes.value);
  return groups;
});
const found = computed(() => groups.value.flatMap((g) => g.rows));
// An instruction that failed to parse says so beside the tool rows it found.
const missed = computed(() => searched.value.missed);
watch([query, found], ([q, list], [last, previous]) => {
  // A provider can finish while someone is moving through the list with the keyboard.
  const key = previous[at.value]?.key;
  const index = q === last ? list.findIndex((r) => r.key === key) : 0;
  at.value = needsChoice(q) && (q !== last || !key) ? -1 : Math.max(0, index);
});
watch([at, query], async ([i]) => {
  await nextTick();
  if (i === 0) document.getElementById('palette-list')?.scrollTo?.(0, 0);
  else document.getElementById('pal-' + i)?.scrollIntoView?.({ block: 'nearest' });
});
function key(e: KeyboardEvent) {
  if (e.isComposing || e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
  if (e.key === 'ArrowDown') at.value = Math.max(0, Math.min(found.value.length - 1, at.value + 1));
  else if (e.key === 'ArrowUp') at.value = Math.max(0, at.value - 1);
  else if (e.key === 'Enter' && at.value < 0) at.value = 0;
  else if (e.key === 'Enter') go(found.value[at.value]);
  else return;
  e.preventDefault();
}
function shortcuts() {
  palette.value = false;
  settingsAt.value = 'Shortcuts';
  show('settings');
}
function go(r?: Row) {
  if (!r) return;
  // Read before closing: what the box found is gone with it.
  const asked = query.value,
    files = 'command' in r ? filesFor(r.command) : [];
  palette.value = false;
  const trigger = document.activeElement;
  if ('action' in r) r.action.run();
  else if ('recent' in r) void reopen(r.recent);
  else if ('noteId' in r) openReminder(r.noteId);
  else if ('tool' in r) openSearched(r.phrase ?? asked, r.tool.id);
  else if ('studio' in r) openSearched(r.studio.phrase ?? r.studio.name, r.studio.tool);
  else if ('place' in r) {
    if (r.place === 'shortcuts') shortcuts();
    else if (r.place === 'features') manageFeatures();
    else if (r.place === 'updates') openUpdates();
    else show(r.place);
  } else openCommand(asked, r.option, files);
  if (!('action' in r))
    void nextTick(() => {
      if (
        !document.querySelector('[aria-modal=true]') &&
        (document.activeElement === document.body || document.activeElement === trigger)
      )
        document.getElementById('main')?.focus();
    });
}
</script>
<template>
  <ModalDialog title="Command palette" class="palette" @close="palette = false">
    <input
      v-model="query"
      class="input big"
      autofocus
      autocomplete="off"
      :placeholder="settings.keepRecents ? 'Find a tool, action or recent file' : 'Find a tool or action'"
      role="combobox"
      aria-expanded="true"
      aria-controls="palette-list"
      aria-describedby="palette-keys"
      aria-label="Search tools"
      :aria-activedescendant="found.length && at >= 0 ? `pal-${at}` : undefined"
      @keydown="key"
    />
    <div class="row options">
      <label class="row grow"><input type="checkbox" v-model="includeNotes" /> Include local notes</label>
      <button type="button" class="link" @click="shortcuts">Keyboard shortcuts</button>
    </div>
    <p v-if="noteStatus" role="status" class="muted">{{ noteStatus }}</p>
    <p v-if="found.length && query" class="sr" role="status">{{ found.length }} results</p>
    <div id="palette-list" role="listbox" aria-label="Search results">
      <div v-for="group in groups" :key="group.name" role="group" :aria-label="group.name">
        <p class="muted clip" aria-hidden="true">{{ group.name }}</p>
        <ul role="presentation">
          <li
            v-for="(r, i) in group.rows"
            :id="`pal-${group.start + i}`"
            :key="r.key"
            role="option"
            :aria-selected="group.start + i === at"
            @pointermove="at = group.start + i"
            @click="go(r)"
          >
            <template v-if="'recent' in r">
              <AppIcon name="history" /><span class="grow"
                ><strong class="clip">{{ r.recent.name }}</strong
                ><span class="muted clip">{{ r.recent.folder }}</span></span
              >
            </template>
            <template v-else-if="'noteId' in r">
              <AppIcon name="book" /><strong class="clip">{{ r.title }}</strong>
            </template>
            <template v-else-if="'place' in r"
              ><AppIcon :name="r.place === 'history' ? 'history' : 'settings'" /><span class="grow"
                ><strong>{{ r.name }}</strong
                ><span class="muted clip">{{ r.summary }}</span></span
              ></template
            ><template v-else-if="'studio' in r"
              ><AppIcon :name="r.studio.icon" /><span class="grow"
                ><strong>{{ r.studio.name }}</strong
                ><span class="muted clip">{{ r.studio.summary }}</span></span
              ></template
            ><template v-else-if="'tool' in r"
              ><AppIcon :name="r.tool.icon" /><span class="grow"
                ><strong>{{ r.phrase ?? searchLabel(query, r.tool) }}</strong
                ><span class="muted clip">{{ r.summary ?? r.tool.summary }}</span></span
              ></template
            ><template v-else-if="'action' in r"
              ><AppIcon :name="r.action.icon" /><strong class="clip">{{ r.action.label }}</strong></template
            ><template v-else
              ><AppIcon name="play" /><span class="grow"
                ><strong>{{ r.command.title }}</strong
                ><span class="muted">{{ r.command.steps.join(', then ') }}</span
                ><span class="muted clip">{{ scope(r.command) }}. {{ r.command.output }}.</span></span
              ></template
            >
          </li>
        </ul>
      </div>
    </div>
    <p v-if="missed" class="muted" role="status">
      “{{ missed }}” isn’t something this box understands. Name the pages, size, format or language, for example “compress below 2
      MB”.
    </p>
    <p v-if="!found.length && !missed && !noteStatus" role="status" class="muted">
      No matches. Try a shorter search, such as “crop” or “sign”.
    </p>
    <p id="palette-keys" class="muted">
      ↑ ↓ to choose · Enter to open · Esc to close<br />
      {{ label(combo('palette')) }} opens this palette.<template v-if="combo('palette') === 'Mod+K'">
        In a paragraph, note or spreadsheet cell, it can edit a link instead.</template
      >
    </p>
  </ModalDialog>
</template>
<style scoped>
.big {
  min-height: 42px;
  font-size: 16px;
}
.options,
#palette-keys,
[role='group'] > p {
  font-size: var(--text-s);
}
.options label,
.options button {
  min-height: 28px;
}
#palette-list {
  overflow: auto;
  margin: 0 -8px;
  max-height: 48vh;
}
[role='group'] > p {
  padding: 6px 10px;
  font-weight: 600;
}
ul {
  display: grid;
  gap: 2px;
  grid-template-columns: minmax(0, 1fr);
}
li {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 8px 10px;
  border-radius: var(--r);
}
li[aria-selected='true'] {
  background: var(--tint);
}
li > svg {
  color: var(--action);
}
li .grow {
  display: grid;
  font-size: 13px;
}
li strong {
  font-size: 14px;
  font-weight: 550;
}
.palette :deep(.dialog) {
  width: min(560px, 100%);
  max-height: calc(96vh - 48px);
  grid-template-columns: minmax(0, 1fr);
  gap: 8px;
  align-self: start;
  margin-top: 4vh;
}
</style>
