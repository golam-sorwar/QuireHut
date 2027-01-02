<script setup lang="ts">
import DueList from '@/notes/reminders/DueList.vue';
import { alertTarget } from '@/notes/reminders/schedule';
import { computed, onMounted, ref, useTemplateRef, watch } from 'vue';
import type { EarlierTab } from '@/bindings/EarlierTab';
import type { HistoryItem } from '@/bindings/HistoryItem';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { combo, label } from '@/lib/shortcuts';
import BrandMark from '@/components/BrandMark.vue';
import FileThumb from '@/components/FileThumb.vue';
import { call } from '@/lib/bridge';
import { settingsAt } from '@/lib/components';
import { bytes, plural } from '@/lib/format';
import { interrupted, refreshTransfers, unfinished } from '@/lib/transfers';
import {
  capabilities,
  chooseAnother,
  earlierTabs,
  forgetEarlierTabs,
  openEarlierTabs,
  currentOffer,
  notify,
  openCommand,
  pickAndOpen,
  imageEdits,
  forgetUnsaved,
  leftovers,
  manageFeatures,
  openSearched,
  openTool,
  openTransfer,
  offeredFiles,
  palette,
  recover,
  history,
  refreshHistory,
  reopen,
  report,
  settings,
  show,
  showRunning,
  track,
} from '@/lib/store';
import { featuredStudios, findAnything, needsChoice, searchLabel, type SearchRow } from '@/lib/search';
import { homeTools, pdfSections, quickPdfTools, suited, toolById } from '@/lib/tools';
import { openUpdates } from '@/lib/updates';
const query = ref('');
watch(alertTarget, (target) => {
  if (target) query.value = '';
});
const searching = computed(() => query.value.trim().length > 0);
const found = computed(() => findAnything(query.value, capabilities.value?.ocrLanguages ?? [], settings.ocrLanguages));
const home = computed(() => homeTools(settings.favourites, settings.homeSet));
const allPdf = ref(false);
const pdfGroups = computed(() => (allPdf.value ? pdfSections() : [{ name: 'PDF', list: quickPdfTools() }]));
const toolGroups = computed(() => {
  const studios = featuredStudios();
  const shown = new Set([...studios, ...pdfGroups.value.flatMap((g) => g.list)]);
  const other = [...home.value.chosen, ...home.value.popular].filter((t) => !shown.has(t));
  return [{ name: 'Studios', list: studios }, ...pdfGroups.value, { name: 'Tools', list: other }].filter((g) => g.list.length);
});
const suggestions = computed(() => {
  const f = offeredFiles()[0];
  if (searching.value || f?.info?.type !== 'image' || (!f.info.hasGps && f.bytes <= 1_000_000)) return [];
  const edited = imageEdits.get(currentOffer.value?.id ?? '')?.changed();
  return suited(f)
    .filter((t) => !edited || t.view === 'image')
    .slice(0, 3);
});
const removal = ref<{ kind: 'changes' | 'batch' | 'transfer'; id: string; name: string } | null>(null);
async function discard() {
  const request = removal.value;
  removal.value = null;
  if (!request) return;
  if (request.kind === 'changes') {
    const u = leftovers.value.find((x) => x.id === request.id);
    if (u) await forgetUnsaved(u);
  } else if ((request.kind === 'batch' ? unfinished.value : interrupted.value).some((x) => x.id === request.id)) {
    await forget(request.id, request.kind === 'transfer');
  }
}
function openRow(r: SearchRow) {
  if ('tool' in r) openSearched(r.phrase ?? query.value, r.tool.id);
  else if ('place' in r) {
    if (r.place === 'shortcuts') {
      settingsAt.value = 'Shortcuts';
      show('settings');
    } else if (r.place === 'features') manageFeatures();
    else if (r.place === 'updates') openUpdates();
    else show(r.place);
  } else
    openCommand(
      query.value,
      r.option,
      offeredFiles().filter((f) => f.info?.type === r.command.kind),
    );
  query.value = '';
}
/** What a result says, whichever kind of row it is. */
const said = (r: SearchRow) =>
  'tool' in r
    ? { icon: r.tool.icon, name: r.phrase ?? searchLabel(query.value, r.tool), summary: r.summary ?? r.tool.summary }
    : 'place' in r
      ? { icon: r.place === 'history' ? ('history' as const) : ('settings' as const), name: r.name, summary: r.summary }
      : { icon: 'play' as const, name: r.command.title, summary: `${r.command.steps.join(', then ')}. ${r.command.output}.` };
const field = useTemplateRef<HTMLInputElement>('field');
const results = useTemplateRef<HTMLElement>('results');
function clearSearch() {
  query.value = '';
  field.value?.focus();
}
function searchKey(e: KeyboardEvent, index = -1) {
  if (e.isComposing || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey || !searching.value) return;
  if (e.key === 'Escape') clearSearch();
  else if (e.key === 'Enter' && index < 0 && found.value.rows[0]) {
    if (needsChoice(query.value)) results.value?.querySelector<HTMLButtonElement>('.card')?.focus();
    else openRow(found.value.rows[0]);
  } else if (e.key === 'ArrowDown' || (e.key === 'ArrowUp' && index >= 0)) {
    const next = index + (e.key === 'ArrowDown' ? 1 : -1);
    if (next < 0) field.value?.focus();
    else results.value?.querySelectorAll<HTMLButtonElement>('.card')[next]?.focus();
  } else return;
  e.preventDefault();
  e.stopPropagation();
}
const over = ref(false);
async function forget(id: string, transfer: boolean) {
  await call(transfer ? 'forgetInterrupted' : 'forgetUnfinished', { id }).catch(report);
  await refreshTransfers().catch(report);
}
async function goOn(id: string) {
  try {
    openTransfer(await call('resumeTransfer', { id }));
    await refreshTransfers();
  } catch (e) {
    report(e);
  }
}
async function finish(id: string) {
  try {
    const job = await call('resume', { id });
    if (job) {
      await track(job);
      notify('The rest is being worked on', 'You can leave this page. It keeps going.', 'info', {
        label: 'What’s running',
        run: showRunning,
      });
    }
    await refreshTransfers();
  } catch (e) {
    report(e);
  }
}
const recent = computed(() => history.value.filter((h) => h.file).slice(0, 6));
async function forgetRecent(h: HistoryItem) {
  await call('forgetHistory', { id: h.id }).catch(report);
  await refreshHistory();
}
/** A few names say enough. The rest are one press away. */
const FEW = 6;
const everyTab = ref(false);
const listedTabs = computed(() => (everyTab.value ? earlierTabs.value : earlierTabs.value.slice(0, FEW)));
const present = computed(() => earlierTabs.value.filter((t) => !t.missing).length);
const tabTitle = (t: EarlierTab) => (!t.file && t.tool ? toolById(t.tool)?.name : undefined) ?? t.title;
const about = (t: EarlierTab) =>
  t.missing ? 'Moved, renamed or deleted since' : t.file && t.tool ? (toolById(t.tool)?.name ?? '') : '';
const tabIcon = (t: EarlierTab) => (t.missing ? 'warning' : (t.tool && toolById(t.tool)?.icon) || 'page');
onMounted(refreshHistory);
</script>
<template>
  <div class="home scroll">
    <section
      class="hero"
      :class="{ over }"
      @dragenter="over = true"
      @dragover.prevent="over = true"
      @dragleave.self="over = false"
      @drop.prevent="over = false"
    >
      <div class="backdrop" aria-hidden="true">
        <span class="sheet one"></span>
        <span class="sheet two"></span>
        <span class="sheet three"></span>
        <svg class="contours" viewBox="0 0 900 280" preserveAspectRatio="none">
          <g fill="none" stroke="currentColor" stroke-width="1">
            <path d="M-40 250C100 180 190 250 310 150S510 90 700 160" opacity=".22" />
            <path d="M-40 282C110 210 210 278 340 180S550 120 780 190" opacity=".15" />
            <path d="M-40 314C120 240 230 306 370 210S590 150 900 220" opacity=".1" />
          </g>
        </svg>
      </div>
      <div class="say">
        <h1>{{ over ? 'Drop to open' : 'What would you like to work on?' }}</h1>
        <p>Drop PDFs, pictures or documents anywhere here. Your files stay on this computer.</p>
        <div class="entry">
          <div class="search" role="search">
            <AppIcon name="search" :size="20" />
            <input
              ref="field"
              v-model="query"
              type="search"
              placeholder="Search tools or type what to do"
              aria-label="Search tools or type what to do, for example compress PDF or PDF to Word"
              :aria-controls="searching ? 'home-results' : undefined"
              autocomplete="off"
              @keydown="searchKey($event)"
            />
          </div>
          <button type="button" class="btn open" @click="openSearched('new note', 'notes')">
            <AppIcon name="plus" :size="16" />New note
          </button>
          <button type="button" class="btn open" @click="pickAndOpen">
            Open files… <span class="muted">{{ label(combo('open')) }}</span>
          </button>
        </div>
        <button type="button" class="palette-link" @click="palette = true">
          <kbd>{{ label(combo('palette')) }}</kbd> Search tools<template v-if="settings.keepRecents">, recent files</template> and
          notes
        </button>
      </div>
      <div class="art" aria-hidden="true">
        <BrandMark :size="156" class="mark" />
      </div>
    </section>
    <DueList v-if="!searching" home />
    <section v-if="currentOffer" class="row wrap">
      <p class="grow clip">Use current file {{ currentOffer.name }}</p>
      <button v-for="tool in suggestions" :key="tool.id" type="button" class="btn quiet" @click="openTool(tool.id)">
        {{ tool.name }}<template v-if="tool.id === 'image-privacy'"> · GPS</template
        ><template v-if="tool.id === 'compress-image'"> · {{ bytes(offeredFiles()[0]!.bytes) }}</template>
      </button>
      <button type="button" class="btn" @click="chooseAnother()">Choose another</button>
    </section>
    <section v-if="!searching && leftovers.length" aria-labelledby="kept" class="kept">
      <h2 id="kept">Changes that weren’t saved</h2>
      <p class="muted">QuireHut closed before this work was saved. Open and save anything you want to keep.</p>
      <ul>
        <li v-for="u in leftovers" :key="u.id" class="row wrap">
          <AppIcon :name="u.kind === 'picture' ? 'image' : u.kind === 'form' ? 'form' : 'page'" :size="20" />
          <span class="grow clip"
            >{{ u.name }}
            <span class="muted"
              ><template v-if="u.kind">{{ u.kind === 'picture' ? 'Picture edits' : 'Form fields' }}, </template
              ><template v-if="u.changes">{{ u.changes === 1 ? 'One change' : `${u.changes} changes` }}, </template>
              {{ new Date(u.when).toLocaleString(settings.language, { dateStyle: 'medium', timeStyle: 'short' }) }}</span
            ></span
          >
          <button
            type="button"
            class="btn"
            :aria-label="`Discard unsaved work in ${u.name}`"
            @click="removal = { kind: 'changes', id: u.id, name: u.name }"
          >
            Discard</button
          ><button type="button" class="btn primary" :aria-label="`Open ${u.name} with its changes`" @click="recover(u)">
            Open with changes
          </button>
        </li>
      </ul>
    </section>
    <section v-if="!searching && (unfinished.length || interrupted.length)" aria-labelledby="stopped" class="kept">
      <h2 id="stopped">Work that was interrupted</h2>
      <p class="muted">
        QuireHut ended before this was finished. Results that were saved are kept, and your originals are unchanged unless you
        chose to move them.
      </p>
      <ul>
        <li v-for="u in unfinished" :key="u.id" class="row wrap">
          <AppIcon name="batch" :size="20" />
          <span class="grow clip"
            >{{ u.files === 1 ? u.name : `${u.name} and ${plural(u.files - 1, 'more file')}` }}
            <span class="muted"
              >{{ u.done.toLocaleString() }} of {{ u.files.toLocaleString() }} done, into {{ u.folder }}</span
            ></span
          >
          <button
            type="button"
            class="btn"
            :aria-label="`Forget the batch with ${u.name}`"
            @click="removal = { kind: 'batch', id: u.id, name: u.name }"
          >
            Forget</button
          ><button type="button" class="btn primary" :aria-label="`Finish the batch with ${u.name}`" @click="finish(u.id)">
            Finish the rest
          </button>
        </li>
        <li v-for="t in interrupted" :key="t.id" class="row wrap">
          <AppIcon name="copy" :size="20" />
          <span class="grow clip"
            >{{ t.from }} to {{ t.to }}
            <span class="muted">{{ t.done.toLocaleString() }} of {{ t.files.toLocaleString() }} copied</span></span
          >
          <button
            type="button"
            class="btn"
            :aria-label="`Forget the transfer of ${t.from}`"
            @click="removal = { kind: 'transfer', id: t.id, name: t.from }"
          >
            Forget</button
          ><button type="button" class="btn primary" :aria-label="`Go on with the transfer of ${t.from}`" @click="goOn(t.id)">
            Go on
          </button>
        </li>
      </ul>
    </section>
    <section v-if="searching" id="home-results" aria-labelledby="found">
      <header class="row">
        <h2 id="found" class="grow">
          {{ found.closest ? 'Closest tools' : 'Search results'
          }}<span v-if="found.rows.length" class="sr" role="status"> {{ found.rows.length }} results</span>
        </h2>
        <button type="button" class="link" @click="show('tools')">All tools</button
        ><button type="button" class="link" @click="clearSearch">Clear</button>
      </header>
      <ul v-if="found.rows.length" ref="results" class="favs">
        <li v-for="(r, i) in found.rows" :key="r.key">
          <button type="button" class="card" @keydown="searchKey($event, i)" @click="openRow(r)">
            <span class="ic"><AppIcon :name="said(r).icon" :size="22" /></span
            ><span class="grow"
              ><strong>{{ said(r).name }}</strong
              ><span>{{ said(r).summary }}</span></span
            >
          </button>
        </li>
      </ul>
      <p v-if="found.missed" class="muted" role="status">
        “{{ found.missed }}” isn’t something this box understands. Name the pages, size, format or language, for example “compress
        below 2 MB”.
      </p>
      <p v-else-if="!found.rows.length" class="muted" role="status">
        No tool matches “{{ query.trim() }}”. Try a simpler word, such as “shrink”, “join” or “scan”.
      </p>
    </section>
    <template v-else>
      <section v-if="settings.keepRecents && earlierTabs.length" class="earlier" aria-labelledby="earlier">
        <header class="row wrap">
          <h2 id="earlier" class="grow">Tabs from your last day</h2>
          <button
            v-if="earlierTabs.length > FEW"
            type="button"
            class="link"
            :aria-expanded="everyTab"
            @click="everyTab = !everyTab"
          >
            {{ everyTab ? 'Show fewer' : `Show all ${earlierTabs.length}` }}
          </button>
          <button type="button" class="link" aria-label="Forget the tabs from your last day" @click="forgetEarlierTabs()">
            Forget
          </button>
          <button v-if="present > 1" type="button" class="btn" @click="openEarlierTabs(earlierTabs)">
            <AppIcon name="history" :size="16" />Open {{ present === 2 ? 'both' : `all ${present}` }} again
          </button>
        </header>
        <ul class="recent">
          <li v-for="t in listedTabs" :key="t.id" :class="{ gone: t.missing }">
            <button v-if="!t.missing" type="button" class="recent-open" @click="openEarlierTabs([t])">
              <span class="tab-icon"><AppIcon :name="tabIcon(t)" :size="20" /></span
              ><span class="grow clip">{{ tabTitle(t) }}</span
              ><span class="muted clip">{{ about(t) }}</span>
            </button>
            <p v-else class="recent-open">
              <span class="tab-icon"><AppIcon :name="tabIcon(t)" :size="20" /></span
              ><span class="grow"
                ><span class="clip">{{ tabTitle(t) }}</span
                ><span class="muted">{{ about(t) }}</span></span
              >
            </p>
          </li>
        </ul>
      </section>
      <section v-if="settings.keepRecents && history.length" aria-labelledby="rec">
        <header class="row">
          <h2 id="rec" class="grow">Recent files</h2>
          <button type="button" class="link" @click="show('history')">Full history</button>
        </header>
        <ul v-if="recent.length" class="recent">
          <li v-for="h in recent" :key="h.id">
            <button type="button" class="recent-open" @click="reopen(h)">
              <FileThumb :handle="h.file!.handle" :name="h.name" :size="40" /><span class="grow clip">{{ h.name }}</span
              ><span class="muted num">{{ bytes(h.file!.bytes) }}</span>
            </button>
            <button
              type="button"
              class="icon-btn recent-remove"
              title="Remove from recent files"
              :aria-label="`Remove ${h.name} from recent files`"
              @click="forgetRecent(h)"
            >
              <AppIcon name="close" :size="15" />
            </button>
          </li>
        </ul>
        <p v-else class="muted">These files are no longer available. Open a file to continue.</p>
      </section>
      <section id="fav" aria-label="Tools">
        <header class="row">
          <h2 class="grow">Studios</h2>
          <button type="button" class="link" @click="show('tools')">All tools</button>
        </header>
        <template v-for="group in toolGroups" :key="group.name">
          <header v-if="group.name === 'PDF' || group.name === 'File'" class="row">
            <h2 class="grow">PDF</h2>
            <button type="button" class="link" :aria-expanded="allPdf" @click="allPdf = !allPdf">
              {{ allPdf ? 'Show shortcuts' : 'All PDF actions' }}
            </button>
          </header>
          <h2 v-if="group.name === 'Tools'">Tools</h2>
          <h3 v-else-if="group.name !== 'Studios' && group.name !== 'PDF'">{{ group.name }}</h3>
          <ul class="favs">
            <li v-for="t in group.list" :key="t.id">
              <button type="button" class="card" @click="openTool(t.id)">
                <span class="ic"><AppIcon :name="t.icon" :size="22" /></span
                ><span class="grow"
                  ><strong>{{ searchLabel('', t) }}</strong
                  ><span>{{ t.summary }}</span></span
                >
              </button>
            </li>
          </ul>
        </template>
      </section>
    </template>
    <ModalDialog
      v-if="removal"
      :title="removal.kind === 'changes' ? 'Discard unsaved work?' : 'Forget this unfinished ' + removal.kind + '?'"
      @close="removal = null"
    >
      <p class="clip">{{ removal.name }}</p>
      <p>
        {{
          removal.kind === 'changes'
            ? 'Discarding this work may delete your only copy. This cannot be undone.'
            : 'You will no longer be able to resume this work. Completed files stay where they are.'
        }}
      </p>
      <div class="actions">
        <button type="button" class="btn danger" @click="discard">
          {{ removal.kind === 'changes' ? 'Discard' : 'Forget' }}</button><button
          type="button"
          class="btn primary"
          autofocus
          @click="removal = null"
        >
          Keep
        </button>
      </div>
    </ModalDialog>
  </div>
</template>
<style scoped>
.home {
  height: 100%;
  display: grid;
  grid-auto-rows: max-content;
  gap: clamp(22px, 2.4vw, 30px);
  align-content: start;
  padding: 28px clamp(16px, 3vw, 40px) 40px;
}
.home > section {
  max-width: 1320px;
  width: 100%;
  margin: 0 auto;
}
.kept {
  display: grid;
  gap: 8px;
  padding: 18px 20px;
  border: 1px solid var(--line);
  border-radius: 14px;
  background: var(--raised);
}
.kept ul {
  display: grid;
  gap: 8px;
}
.hero {
  position: relative;
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  column-gap: clamp(20px, 4vw, 56px);
  min-height: 0;
  padding: clamp(24px, 3vw, 38px) clamp(22px, 3.5vw, 44px);
  border-radius: 18px;
  overflow: hidden;
  background:
    radial-gradient(circle at 82% 24%, rgb(78 217 138 / 0.16), transparent 32%),
    linear-gradient(135deg, #0d5c36 0%, #0e4b35 55%, #0a3d2c 100%);
  color: #f2fbf6;
  transition: box-shadow var(--slow);
  isolation: isolate;
}
.hero.over {
  box-shadow: 0 0 0 3px var(--focus);
}
.backdrop {
  position: absolute;
  inset: 0;
  z-index: 0;
  overflow: hidden;
  pointer-events: none;
}
.backdrop::before {
  content: '';
  position: absolute;
  inset: 0;
  background:
    radial-gradient(62% 145% at -4% 112%, rgb(78 217 138 / 0.24), transparent 62%),
    radial-gradient(42% 95% at 20% -35%, rgb(240 154 0 / 0.1), transparent 68%),
    repeating-linear-gradient(118deg, rgb(255 255 255 / 0.025) 0 1px, transparent 1px 30px);
}
.sheet {
  position: absolute;
  border-radius: 20px;
  border: 1px solid rgb(255 255 255 / 0.1);
  background: linear-gradient(145deg, rgb(255 255 255 / 0.075), rgb(255 255 255 / 0.008));
  box-shadow: 0 18px 38px rgb(0 0 0 / 0.1);
}
.sheet.one {
  width: 170px;
  height: 214px;
  left: -68px;
  bottom: -142px;
  rotate: -17deg;
}
.sheet.two {
  width: 142px;
  height: 186px;
  left: 42px;
  bottom: -148px;
  rotate: 8deg;
  border-color: rgb(255 255 255 / 0.13);
}
.sheet.three {
  width: 104px;
  height: 138px;
  left: 136px;
  bottom: -118px;
  rotate: 22deg;
  border-color: rgb(240 154 0 / 0.22);
  background: linear-gradient(145deg, rgb(240 154 0 / 0.09), rgb(255 255 255 / 0.01));
}
.contours {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  color: #b9f3d8;
  opacity: 0.55;
  mask-image: linear-gradient(90deg, #000 0%, rgb(0 0 0 / 0.55) 48%, transparent 76%);
}
.say {
  position: relative;
  z-index: 1;
  display: grid;
  gap: 10px;
  max-width: 760px;
}
.hero h1 {
  font-size: 32px;
}
.hero p {
  color: #c3dfd2;
  font-size: 15px;
  max-width: 42ch;
}
.entry {
  display: flex;
  flex-wrap: wrap;
  gap: 12px;
  align-items: center;
  margin-top: 4px;
}
.open {
  min-height: 46px;
  color: var(--ink);
}
.palette-link {
  justify-self: start;
  min-height: 28px;
  font-size: var(--text-s);
}
.palette-link:hover {
  text-decoration: underline;
}
.palette-link kbd {
  padding: 2px 5px;
  margin-right: 4px;
  border: 1px solid currentColor;
  border-radius: var(--r-s);
}
.search {
  flex: 1 1 270px;
  min-width: 0;
  position: relative;
  display: flex;
  align-items: center;
  width: min(560px, 100%);
}
.search > svg {
  position: absolute;
  left: 14px;
  color: #2e6a55;
  pointer-events: none;
}
.search input {
  width: 100%;
  min-height: 46px;
  padding: 0 14px 0 44px;
  border-radius: 12px;
  border: 1px solid transparent;
  background: #f4fbf7;
  color: #102a20;
  font-size: 15px;
  box-shadow: 0 2px 10px rgb(0 0 0 / 0.16);
}
.search input::placeholder {
  color: #51675d;
}
.search input:focus {
  border-color: #fff;
  box-shadow: 0 0 0 3px rgb(255 255 255 / 0.35);
}
.wrap {
  flex-wrap: wrap;
  margin-top: 12px;
}
.art {
  position: relative;
  z-index: 1;
  display: grid;
  place-items: center;
  width: clamp(128px, 14vw, 172px);
  aspect-ratio: 1;
  flex: none;
}
.art::before,
.art::after {
  content: '';
  position: absolute;
  z-index: -1;
}
.art::before {
  inset: -10%;
  border-radius: 30%;
  border: 1px solid rgb(242 251 246 / 0.14);
  background: rgb(78 217 138 / 0.12);
  rotate: 9deg;
}
.art::after {
  width: 38%;
  aspect-ratio: 1;
  right: -8%;
  top: -6%;
  border-radius: 50%;
  background: rgb(240 154 0 / 0.32);
}
.mark {
  width: 100%;
  height: auto;
  border-radius: 22%;
  filter: drop-shadow(0 14px 28px rgb(0 0 0 / 0.24));
}
header.row {
  margin-bottom: 12px;
  gap: 18px;
}
#fav {
  display: grid;
  gap: 12px;
}
#fav header.row {
  margin: 0;
}
.favs {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(100%, 220px), 1fr));
  gap: 10px;
}
.card {
  display: flex;
  gap: 14px;
  align-items: center;
  width: 100%;
  height: 100%;
  padding: 14px;
  text-align: left;
  border-radius: var(--r-l);
  background: var(--panel);
  border: 1px solid var(--line);
  transition:
    border-color var(--fast),
    box-shadow var(--slow),
    translate var(--slow) var(--ease);
}
.card:hover {
  border-color: color-mix(in srgb, var(--action) 45%, var(--line));
  box-shadow: var(--shadow-2);
  translate: 0 -1px;
}
.card .grow {
  display: grid;
  gap: 1px;
}
.card span span {
  color: var(--muted);
  font-size: 13px;
  line-height: 1.35;
}
.ic {
  display: grid;
  place-items: center;
  width: 44px;
  height: 44px;
  flex: none;
  border-radius: 12px;
  background: var(--tint);
  color: var(--action);
}
.recent {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(100%, 330px), 1fr));
  gap: 8px;
}
.recent li {
  display: flex;
  align-items: center;
  gap: 2px;
  min-width: 0;
  padding-right: 4px;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: var(--panel);
  transition:
    border-color var(--fast),
    box-shadow var(--fast);
}
.recent li:hover {
  border-color: color-mix(in srgb, var(--action) 30%, var(--line));
  box-shadow: var(--shadow-1);
}
.recent-open {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 7px 8px;
  border-radius: 10px;
  text-align: left;
}
.recent-open:hover {
  background: var(--canvas);
}
.tab-icon {
  display: grid;
  place-items: center;
  flex: none;
  width: 40px;
  height: 40px;
  color: var(--action);
}
.gone .tab-icon {
  color: var(--warn);
}
.gone .grow {
  display: grid;
  font-size: 13px;
}
.earlier header.wrap {
  margin-top: 0;
}
.recent-remove {
  width: 30px;
  height: 30px;
}
@media (max-width: 1100px) {
  .home {
    gap: 24px;
  }
  .hero {
    column-gap: 24px;
    padding: 24px 26px;
  }
  .hero h1 {
    font-size: 27px;
  }
  .art {
    width: 116px;
  }
}
@media (max-width: 1000px) {
  .home {
    padding: 22px 18px 32px;
  }
}
@media (max-width: 860px) {
  .hero {
    grid-template-columns: 1fr;
    min-height: 0;
  }
  .art {
    display: none;
  }
}
</style>
