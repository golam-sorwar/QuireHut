<script setup lang="ts">
/** Simple video editor: put clips in order, trim them, and save one video. */
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Operation } from '@/bindings/Operation';
import AppIcon from '@/components/AppIcon.vue';
import StudioHeader from '@/components/work/StudioHeader.vue';
import SidePanel from '@/components/work/SidePanel.vue';
import ToolRow from '@/components/work/ToolRow.vue';
import ToolButton from '@/components/work/ToolButton.vue';
import { call, asError } from '@/lib/bridge';
import { brief, mediaUrl, type Shown } from '@/lib/clip';
import { explain } from '@/lib/format';
import { writeTime } from '@/lib/media';
import { identify, notify, report } from '@/lib/store';
import {
  addFiles,
  clipEnd,
  clipLength,
  commit,
  emptyProject,
  historyOf,
  loadProject,
  markMissing,
  moveClipBy,
  redo,
  removeClip,
  saveDraft,
  selectClip,
  undo,
  updateClip,
  type Clip,
  type FilmHistory,
  type Tint,
  type Transition,
} from '@/film/project';

const props = defineProps<{ id: string; files: OpenedFile[] }>();

const history = ref<FilmHistory>(historyOf(emptyProject()));
const project = computed(() => history.value.present);
const clips = computed(() => project.value.clips);
const selected = computed(() => clips.value.find((c) => c.id === project.value.selected) ?? clips.value[0] ?? null);
const player = ref<HTMLVideoElement | null>(null);
const playing = ref(false);
const currentId = ref<string | null>(null);
const pendingAt = ref<number | null>(null);
const notice = ref('');
const recovered = ref(false);
const failed = ref(false);
const light = ref<(Shown & { from: number }) | null>(null);
const sample = ref<Shown | null>(null);
const sampleFailed = ref(false);
const busy = ref<'' | 'light' | 'sample'>('');
const problem = ref('');
let job = '';
let gen = 0;
let saveTimer: number | undefined;

function apply(next: typeof project.value) {
  history.value = commit(history.value, next);
}

function set(next: typeof project.value) {
  history.value = { ...history.value, present: next };
}

function pick(id: string) {
  history.value = commit(history.value, selectClip(project.value, id));
  currentId.value = id;
  failed.value = false;
  releaseLight();
}

function addClipFiles(files: OpenedFile[]) {
  apply(addFiles(project.value, files));
}

async function addClips() {
  try {
    const picked = await call('pickFiles', { many: true, kinds: ['media'] });
    const files: OpenedFile[] = [];
    for (const raw of picked) {
      const f = await identify(raw);
      if (f.error) {
        const x = explain(f.error);
        notify(`${f.name}: ${x.title}`, x.next, 'error');
        continue;
      }
      if (f.info?.type !== 'media') {
        notify(`${f.name}: not a video or audio file`);
        continue;
      }
      files.push(f);
    }
    addClipFiles(files);
  } catch (e) {
    report(e);
  }
}

function removeSelected() {
  if (!selected.value) return;
  const id = selected.value.id;
  apply(removeClip(project.value, id));
  if (currentId.value === id) {
    currentId.value = project.value.selected;
    failed.value = false;
    releaseLight();
  }
}

function move(step: number) {
  if (!selected.value) return;
  apply(moveClipBy(project.value, selected.value.id, step));
}

function patch(patchValue: Partial<Clip>) {
  if (!selected.value) return;
  apply(updateClip(project.value, selected.value.id, patchValue));
}

const current = computed(() => clips.value.find((c) => c.id === currentId.value) ?? selected.value ?? clips.value[0] ?? null);

const playerSrc = computed(() => {
  if (light.value) return light.value.url;
  const c = current.value;
  if (!c || c.missing) return '';
  return mediaUrl(c.handle);
});

const playerOffset = computed(() => light.value?.from ?? 0);

async function playFromClip(clip: Clip, at: number) {
  currentId.value = clip.id;
  failed.value = false;
  pendingAt.value = at;
  playing.value = true;
  await nextTick();
  const el = player.value;
  if (!el) return;
  el.volume = Math.max(0, Math.min(1, clip.volume));
  const seek = Math.max(0, clip.start + at - playerOffset.value);
  try {
    if (el.readyState >= 1) el.currentTime = seek;
  } catch {
    // will seek on load
  }
  try {
    await el.play();
  } catch {
    // will play after load
  }
}

async function togglePlay() {
  const el = player.value;
  if (!el) return;
  if (playing.value) {
    el.pause();
    playing.value = false;
    return;
  }
  const clip = current.value ?? clips.value.find((c) => !c.missing) ?? null;
  if (!clip) return;
  if (!currentId.value) currentId.value = clip.id;
  await playFromClip(current.value ?? clip, 0);
}

function onPause() {
  playing.value = false;
}

function onTime() {
  const el = player.value;
  const c = current.value;
  if (!el || !c) return;
  const now = el.currentTime + playerOffset.value;
  const end = clipEnd(c);
  if (end > 0 && now >= end - 0.05) {
    void nextClip();
  }
}

async function nextClip() {
  const i = clips.value.findIndex((c) => c.id === current.value?.id);
  const next = clips.value.slice(i + 1).find((c) => !c.missing);
  if (!next) {
    const el = player.value;
    if (el) {
      el.pause();
      playing.value = false;
    }
    return;
  }
  await playFromClip(next, 0);
}

function onError() {
  const c = current.value;
  if (!c) return;
  failed.value = true;
  playing.value = false;
}

async function useMissing() {
  const c = current.value;
  if (!c) return;
  apply(markMissing(project.value, c.id, true));
  notify(`${c.name} is missing`, 'The file could not be opened. You can remove it from the project.');
}

function releaseLight() {
  const s = light.value;
  light.value = null;
  if (s) void nextTick(() => s.release());
}

function releaseSample() {
  const s = sample.value;
  sample.value = null;
  if (s) void nextTick(() => s.release());
}

function stop() {
  gen++;
  if (job) void call('cancel', { job }).catch(() => undefined);
  job = '';
  busy.value = '';
}

async function preparePreview() {
  const c = current.value;
  if (!c || busy.value) return;
  const mine = ++gen;
  busy.value = 'light';
  problem.value = '';
  try {
    const file = { handle: c.handle, revision: '', name: c.name, bytes: 0, info: null, error: null } as unknown as OpenedFile;
    const made = await brief(
      file,
      { op: 'media', format: 'webm', settings: { task: 'proxy', start: c.start || 0 } } as unknown as Operation,
      [],
      (id) => {
        if (mine === gen) job = id;
        else void call('cancel', { job: id }).catch(() => undefined);
      },
    );
    if (mine === gen) {
      releaseLight();
      light.value = { ...made, from: c.start || 0 };
      failed.value = false;
      await nextTick();
      const el = player.value;
      if (el) {
        try {
          el.currentTime = 0;
          await el.play();
          playing.value = true;
        } catch {
          /* show the preview */
        }
      }
    } else {
      made.release();
    }
  } catch (e) {
    const info = asError(e);
    if (mine === gen && info.code !== 'cancelled') problem.value = explain(info).title;
  } finally {
    if (mine === gen) {
      busy.value = '';
      job = '';
    }
  }
}

async function showExactly() {
  const c = current.value ?? clips.value[0];
  if (!c || busy.value) return;
  const mine = ++gen;
  busy.value = 'sample';
  problem.value = '';
  sampleFailed.value = false;
  try {
    const file = { handle: c.handle, revision: '', name: c.name, bytes: 0, info: null, error: null } as unknown as OpenedFile;
    const len = clipLength(c);
    const settings: Record<string, unknown> = {
      start: c.start || 0,
      duration: Math.min(len > 0 ? len : 5, 5),
    };
    const made = await brief(file, { op: 'media', format: 'mp4', settings } as unknown as Operation, [], (id) => {
      if (mine === gen) job = id;
      else void call('cancel', { job: id }).catch(() => undefined);
    });
    if (mine === gen) {
      releaseSample();
      sample.value = made;
    } else {
      made.release();
    }
  } catch (e) {
    const info = asError(e);
    if (mine === gen && info.code !== 'cancelled') problem.value = explain(info).title;
  } finally {
    if (mine === gen) {
      busy.value = '';
      job = '';
    }
  }
}

function tintFilter(tint: Tint): string {
  switch (tint) {
    case 'warm':
      return 'saturate(1.1) sepia(0.2) hue-rotate(-8deg)';
    case 'cool':
      return 'saturate(0.95) hue-rotate(12deg) brightness(1.02)';
    case 'mono':
      return 'grayscale(1)';
    case 'sepia':
      return 'sepia(0.85)';
    default:
      return 'none';
  }
}

const overlayStyle = computed(() => {
  const c = current.value;
  if (!c) return {};
  return { filter: tintFilter(c.tint) };
});

function onLoaded() {
  const c = current.value;
  const el = player.value;
  if (!c || !el) return;
  el.volume = Math.max(0, Math.min(1, c.volume));
  if (!light.value && c.duration <= 0 && Number.isFinite(el.duration) && el.duration > 0) {
    set(updateClip(project.value, c.id, { duration: el.duration }));
  }
  const at = pendingAt.value;
  if (at !== null) {
    const target = Math.max(0, c.start + at - playerOffset.value);
    try {
      el.currentTime = target;
    } catch {
      /* ignore */
    }
    pendingAt.value = null;
    if (playing.value) void el.play().catch(() => undefined);
    return;
  }
  if (el.currentTime < c.start - playerOffset.value) {
    try {
      el.currentTime = Math.max(0, c.start - playerOffset.value);
    } catch {
      /* ignore */
    }
  }
}

function doUndo() {
  history.value = undo(history.value);
}
function doRedo() {
  history.value = redo(history.value);
}

function saveNow() {
  try {
    saveDraft(project.value);
  } catch {
    /* ignore */
  }
}

function onDrop(event: DragEvent) {
  const items = event.dataTransfer?.files;
  if (!items?.length) return;
  event.preventDefault();
  void (async () => {
    try {
      // dropped OS files are not in our handle system; offer picker guidance
      notify('Use Add clips to choose videos', 'Dropped files from outside can be added with the Add clips button.');
    } catch (e) {
      report(e);
    }
  })();
}

function dragOver(event: DragEvent) {
  event.preventDefault();
}

watch(
  project,
  (p) => {
    window.clearTimeout(saveTimer);
    saveTimer = window.setTimeout(() => saveDraft(p), 300);
  },
  { deep: true },
);

watch(currentId, () => {
  failed.value = false;
  problem.value = '';
  releaseLight();
});

onMounted(() => {
  const saved = loadProject();
  if (saved && saved.clips.length) {
    history.value = historyOf(saved);
    recovered.value = true;
    currentId.value = saved.selected ?? saved.clips[0]?.id ?? null;
    notice.value = 'A video project was restored.';
  }
  if (props.files.length) {
    addClipFiles(props.files);
  }
  if (!currentId.value) currentId.value = clips.value[0]?.id ?? null;
});

onUnmounted(() => {
  window.clearTimeout(saveTimer);
  saveNow();
  stop();
  releaseLight();
  releaseSample();
});

const canUndo = computed(() => history.value.past.length > 0);
const canRedo = computed(() => history.value.future.length > 0);

const menus = computed(() => ({
  Project: [
    { label: 'Add clips…', run: () => void addClips(), icon: 'open' as const },
    { label: 'Undo', run: doUndo, disabled: !canUndo.value, icon: 'undo' as const },
    { label: 'Redo', run: doRedo, disabled: !canRedo.value, icon: 'redo' as const },
  ],
}));

const totalLabel = computed(() => {
  const n = clips.value.length;
  return n ? `${n} clip${n === 1 ? '' : 's'}` : 'No clips';
});

function setStart(v: string) {
  const n = Number(v);
  if (Number.isFinite(n) && n >= 0) patch({ start: n });
}
function setEnd(v: string) {
  if (v === '') {
    patch({ end: null });
    return;
  }
  const n = Number(v);
  if (Number.isFinite(n) && n >= 0) patch({ end: n });
}
function setVolume(v: string) {
  const n = Number(v);
  if (Number.isFinite(n)) patch({ volume: Math.max(0, Math.min(1, n)) });
}

function selectAndLoad(id: string) {
  pick(id);
  const c = clips.value.find((x) => x.id === id);
  if (c) void playFromClip(c, 0).catch(() => undefined);
}
</script>

<template>
  <section class="film-view" data-studio="film" aria-label="Video editor" @dragover="dragOver" @drop="onDrop">
    <StudioHeader kind="document" name="Video editor" :state="totalLabel" :menus="menus">
      <template #actions>
        <ToolButton name="Undo" icon="undo" :disabled="!canUndo" @click="doUndo" />
        <ToolButton name="Redo" icon="redo" :disabled="!canRedo" @click="doRedo" />
      </template>
    </StudioHeader>

    <div class="row-tools" role="toolbar" aria-label="Video editor tools">
      <ToolRow>
        <ToolButton name="Add clips" icon="open" @click="void addClips()" />
        <ToolButton name="Remove" icon="trash" :disabled="!selected" @click="removeSelected" />
        <button type="button" class="btn quiet" :disabled="!selected" @click="move(-1)">Move left</button>
        <button type="button" class="btn quiet" :disabled="!selected" @click="move(1)">Move right</button>
        <ToolButton
          :name="playing ? 'Pause' : 'Play'"
          :icon="playing ? 'pause' : 'play'"
          :disabled="!current"
          @click="void togglePlay()"
        />
        <button type="button" class="btn quiet" :disabled="!current || !!busy" @click="void showExactly()">Show exactly</button>
      </ToolRow>
      <span v-if="busy === 'sample'" class="hint">Making a sample…</span>
      <span v-else-if="busy === 'light'" class="hint">Preparing…</span>
    </div>

    <p v-if="notice" class="note-info" role="status">{{ notice }}</p>
    <p v-if="problem" class="note-warn" role="status"><AppIcon name="warning" :size="16" /> {{ problem }}</p>

    <div class="work">
      <div class="stage">
        <div class="player-wrap">
          <div v-if="!current" class="empty">
            <p class="muted">Add video clips to begin.</p>
            <button type="button" class="btn primary" @click="void addClips()">Add clips</button>
          </div>
          <template v-else>
            <div v-if="current.missing" class="empty">
              <p class="muted">
                <strong>{{ current.name }}</strong> is missing.
              </p>
              <p class="muted">The original file is not available. You can remove this clip from the project.</p>
              <button type="button" class="btn" @click="removeSelected">Remove clip</button>
            </div>
            <div v-else-if="failed" class="empty">
              <p class="muted">This player can’t show this video here.</p>
              <div class="row-gap">
                <button type="button" class="btn" :disabled="busy === 'light'" @click="void preparePreview()">
                  {{ busy === 'light' ? 'Preparing…' : 'Prepare a preview' }}
                </button>
                <button type="button" class="link" @click="void useMissing()">Mark as missing</button>
              </div>
            </div>
            <div v-else class="player-frame">
              <video
                ref="player"
                class="player"
                :src="playerSrc"
                controls
                playsinline
                preload="metadata"
                :style="overlayStyle"
                @loadedmetadata="onLoaded"
                @timeupdate="onTime"
                @pause="onPause"
                @play="playing = true"
                @ended="void nextClip()"
                @error="onError"
              />
              <div v-if="current.title" class="title-overlay" aria-hidden="true">
                <span>{{ current.title }}</span>
              </div>
            </div>
          </template>
        </div>

        <div v-if="sample" class="sample">
          <div class="sample-head">
            <strong>Exact sample</strong>
            <button type="button" class="link" @click="releaseSample()">Close</button>
          </div>
          <p v-if="sampleFailed" class="muted">This player can’t show the sample.</p>
          <video
            v-else
            :src="sample.url"
            controls
            playsinline
            preload="metadata"
            class="sample-video"
            @error="sampleFailed = true"
          />
        </div>

        <section class="timeline" aria-label="Timeline">
          <div class="timeline-head">
            <strong>Timeline</strong>
            <span class="muted">{{ totalLabel }}</span>
          </div>
          <div v-if="!clips.length" class="timeline-empty muted">No clips yet. Add clips or drop them here.</div>
          <ol v-else class="clips" aria-label="Clips">
            <li
              v-for="(clip, i) in clips"
              :key="clip.id"
              :class="['clip', { selected: clip.id === selected?.id, current: clip.id === current?.id, missing: clip.missing }]"
            >
              <button type="button" class="clip-main" @click="pick(clip.id)" @dblclick="selectAndLoad(clip.id)">
                <span class="clip-index num">{{ i + 1 }}</span>
                <span class="clip-name">
                  <span class="name">{{ clip.name }}</span>
                  <span class="meta muted">
                    <span v-if="clip.missing">Missing</span>
                    <span v-else>{{ writeTime(clipLength(clip) || clip.duration) }}</span>
                    <span v-if="clip.title"> · {{ clip.title }}</span>
                  </span>
                </span>
              </button>
              <span class="clip-badges">
                <span v-if="clip.transition !== 'none'" class="badge">{{ clip.transition }}</span>
                <span v-if="clip.tint !== 'none'" class="badge">{{ clip.tint }}</span>
              </span>
            </li>
          </ol>
        </section>
      </div>

      <SidePanel title="Clip" size="film">
        <div v-if="selected" class="panel-body">
          <p class="muted clip-file">{{ selected.name }}</p>
          <label class="field">
            <span class="label">Title</span>
            <input
              class="input"
              type="text"
              :value="selected.title"
              placeholder="Optional title"
              @input="patch({ title: ($event.target as HTMLInputElement).value })"
            />
          </label>
          <div class="two">
            <label class="field">
              <span class="label">Start (s)</span>
              <input
                class="input"
                type="number"
                min="0"
                step="0.1"
                :value="selected.start"
                @change="setStart(($event.target as HTMLInputElement).value)"
              />
            </label>
            <label class="field">
              <span class="label">End (s)</span>
              <input
                class="input"
                type="number"
                min="0"
                step="0.1"
                :value="selected.end ?? ''"
                placeholder="End"
                @change="setEnd(($event.target as HTMLInputElement).value)"
              />
            </label>
          </div>
          <label class="field">
            <span class="label">Volume</span>
            <input
              type="range"
              min="0"
              max="1"
              step="0.05"
              :value="selected.volume"
              @input="setVolume(($event.target as HTMLInputElement).value)"
            />
            <span class="muted num">{{ Math.round(selected.volume * 100) }}%</span>
          </label>
          <label class="field">
            <span class="label">Transition</span>
            <select
              class="select"
              :value="selected.transition"
              @change="patch({ transition: ($event.target as HTMLSelectElement).value as Transition })"
            >
              <option value="none">None</option>
              <option value="fade">Fade</option>
              <option value="slide">Slide</option>
            </select>
            <span class="hint">Shown as a preview in the page.</span>
          </label>
          <label class="field">
            <span class="label">Colour</span>
            <select
              class="select"
              :value="selected.tint"
              @change="patch({ tint: ($event.target as HTMLSelectElement).value as Tint })"
            >
              <option value="none">Normal</option>
              <option value="warm">Warm</option>
              <option value="cool">Cool</option>
              <option value="mono">Black and white</option>
              <option value="sepia">Sepia</option>
            </select>
            <span class="hint">Shown as a preview in the page.</span>
          </label>
          <div class="row-gap">
            <button type="button" class="btn" @click="move(-1)" :disabled="clips.indexOf(selected) <= 0">Move left</button>
            <button type="button" class="btn" @click="move(1)" :disabled="clips.indexOf(selected) >= clips.length - 1">
              Move right
            </button>
          </div>
          <button type="button" class="btn danger-lite" @click="removeSelected">Remove clip</button>
          <p class="hint">The project is saved by itself on this computer.</p>
        </div>
        <p v-else class="muted">Select a clip to change it.</p>
      </SidePanel>
    </div>
  </section>
</template>

<style scoped>
.film-view {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
}
.row-tools {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 0 16px 10px;
  border-bottom: 1px solid var(--line);
}
.note-info,
.note-warn {
  margin: 10px 16px 0;
  padding: 8px 10px;
  border-radius: var(--r-s);
  font-size: 13px;
}
.note-info {
  background: var(--sunken);
  color: var(--muted);
}
.note-warn {
  background: color-mix(in srgb, var(--warn) 10%, transparent);
  color: var(--ink);
  display: flex;
  align-items: center;
  gap: 8px;
}
.work {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  gap: 0;
  min-height: 0;
  flex: 1;
}
.stage {
  min-width: 0;
  min-height: 0;
  overflow: auto;
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 16px;
}
.player-wrap {
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  min-height: 280px;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 12px;
}
.empty {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 10px;
  max-width: 420px;
}
.player-frame {
  position: relative;
  width: 100%;
}
.player {
  display: block;
  width: 100%;
  max-height: min(46vh, 460px);
  background: #101613;
  border-radius: 8px;
}
.title-overlay {
  position: absolute;
  left: 16px;
  right: 16px;
  bottom: 56px;
  display: flex;
  justify-content: center;
  pointer-events: none;
}
.title-overlay span {
  background: rgba(0, 0, 0, 0.58);
  color: #fff;
  padding: 8px 14px;
  border-radius: 6px;
  font-size: 18px;
}
.sample {
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r-m);
  padding: 12px;
}
.sample-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  margin-bottom: 8px;
}
.sample-video {
  width: 100%;
  max-height: 260px;
  background: #101613;
  border-radius: 8px;
}
.timeline {
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r-m);
  padding: 12px;
}
.timeline-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  margin-bottom: 10px;
}
.timeline-empty {
  padding: 18px 8px;
}
.clips {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  gap: 8px;
  overflow-x: auto;
  padding-bottom: 4px;
}
.clip {
  min-width: 180px;
  max-width: 240px;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--sunken);
  padding: 8px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.clip.selected {
  border-color: var(--focus);
  box-shadow: 0 0 0 1px var(--focus);
}
.clip.current .clip-index {
  color: var(--accent);
}
.clip.missing {
  opacity: 0.72;
}
.clip-main {
  display: flex;
  gap: 10px;
  align-items: flex-start;
  text-align: left;
  background: none;
  border: 0;
  padding: 0;
  color: inherit;
  font: inherit;
  cursor: pointer;
  min-width: 0;
}
.clip-index {
  color: var(--muted);
  font-size: 12px;
  min-width: 16px;
}
.clip-name {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.clip-name .name {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  font-size: 13px;
}
.meta {
  font-size: 12px;
}
.clip-badges {
  display: flex;
  gap: 4px;
  flex-wrap: wrap;
}
.badge {
  font-size: 11px;
  padding: 1px 6px;
  border-radius: 999px;
  background: var(--panel);
  border: 1px solid var(--line);
  color: var(--muted);
}
.panel-body {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.clip-file {
  font-size: 13px;
  word-break: break-word;
}
.two {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}
.row-gap {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
}
.danger-lite {
  color: var(--danger, #a33);
}
@media (max-width: 1100px) {
  .work {
    grid-template-columns: 1fr;
  }
}
</style>
