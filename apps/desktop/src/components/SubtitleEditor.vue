<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { asError, call } from '@/lib/bridge';
import { invokeDevTool } from '@/lib/devtools';
import { explain, plural } from '@/lib/format';
import {
  type CaptionCue,
  type CaptionPlace,
  type CaptionSize,
  type CaptionStyle,
  captionFileName,
  findReplace,
  formatTimeInput,
  joinCues,
  makeCue,
  moveCue,
  normalizeCues,
  parseCaptions,
  readTimeInput,
  sortCues,
  splitCue,
  toSrt,
  toVtt,
} from '@/lib/subtitles';
import AppIcon from './AppIcon.vue';

const props = defineProps<{
  cues: CaptionCue[];
  name: string;
  handles: string[];
  disabled?: boolean;
  duration?: number;
}>();
const emit = defineEmits<{
  'update:cues': [value: CaptionCue[]];
  'load-file': [];
  saved: [];
}>();

const lineStyle = defineModel<CaptionStyle>('lineStyle', { default: 'plain' });
const linePlace = defineModel<CaptionPlace>('linePlace', { default: 'bottom' });
const lineSize = defineModel<CaptionSize>('lineSize', { default: 'medium' });

const selected = ref<number | null>(null);
const find = ref('');
const replace = ref('');
const notice = ref('');
const working = ref(false);
const disabled = computed(() => props.disabled || working.value);
const replacing = ref(false);
const source = ref<string>();

const ordered = computed(() => sortCues(props.cues));
const selectedCue = computed(() => props.cues.find((c) => c.id === selected.value) ?? null);
const hasOverlap = computed(() => {
  const s = sortCues(props.cues);
  for (let i = 1; i < s.length; i++) if ((s[i]?.start ?? 0) < (s[i - 1]?.end ?? 0) - 0.001) return true;
  return false;
});

watch(
  () => props.cues,
  (list) => {
    if (selected.value !== null && !list.some((c) => c.id === selected.value)) selected.value = list[0]?.id ?? null;
  },
);

function emitCues(next: CaptionCue[]) {
  replacing.value = false;
  emit('update:cues', next);
}

function update(id: number, patch: Partial<CaptionCue>) {
  emitCues(props.cues.map((c) => (c.id === id ? { ...c, ...patch } : c)));
}

function select(id: number) {
  selected.value = id;
  notice.value = '';
}

function addCue() {
  const last = ordered.value[ordered.value.length - 1];
  const start = last ? last.end : 0;
  const end = Math.min(props.duration || start + 3, start + 3);
  const cue = makeCue(start, Math.max(start + 0.5, end), '');
  emitCues([...props.cues, cue]);
  selected.value = cue.id;
}

function removeCue(id: number) {
  emitCues(props.cues.filter((c) => c.id !== id));
}

function splitSelected() {
  const cue = selectedCue.value;
  if (!cue) return;
  const parts = splitCue(cue);
  if (!parts) {
    notice.value = 'There is not enough time to split this subtitle.';
    return;
  }
  const next = props.cues.flatMap((c) => (c.id === cue.id ? parts : [c]));
  emitCues(next);
  selected.value = parts[0]?.id ?? null;
}

function joinSelected() {
  const cue = selectedCue.value;
  if (!cue) return;
  const list = ordered.value;
  const i = list.findIndex((c) => c.id === cue.id);
  const next = list[i + 1];
  if (!next) {
    notice.value = 'There is no next subtitle to join.';
    return;
  }
  const joined = joinCues(cue, next);
  emitCues(props.cues.filter((c) => c.id !== cue.id && c.id !== next.id).concat(joined));
  selected.value = joined.id;
}

function nudge(delta: number) {
  const cue = selectedCue.value;
  if (!cue) return;
  update(cue.id, moveCue(cue, delta));
}

function setTime(id: number, side: 'start' | 'end', raw: string) {
  const t = readTimeInput(raw);
  const cue = props.cues.find((c) => c.id === id);
  if (t === null || !cue) {
    notice.value = 'Use a time like 0:12.5 or 1:02:03.';
    return;
  }
  if (side === 'start') {
    const start = Math.max(0, Math.min(t, cue.end - 0.04));
    update(id, { start });
  } else {
    const end = Math.max(cue.start + 0.04, t);
    update(id, { end });
  }
  notice.value = '';
}

function doFindReplace() {
  const res = findReplace(props.cues, find.value, replace.value);
  emitCues(res.cues);
  notice.value = find.value ? (res.count === 0 ? 'No matches found.' : `${res.count} changed.`) : '';
}

async function saveAs(kind: 'srt' | 'vtt') {
  if (disabled.value) return;
  const cues = props.cues;
  if (hasOverlap.value || cues.some((cue) => cue.text.split(/\r?\n/).some((line) => !line.trim()))) {
    notice.value = 'Fill in empty lines and check the times before saving.';
    return;
  }
  const clean = normalizeCues(cues);
  const content = kind === 'vtt' ? toVtt(clean) : toSrt(clean);
  working.value = true;
  try {
    const dest = await call('pickSave', { name: captionFileName(props.name, kind) });
    if (!dest) return;
    if (!dest.name.toLowerCase().endsWith('.' + kind)) {
      notice.value = 'Choose a name ending in .' + kind + '.';
      return;
    }
    await invokeDevTool(
      'devtools.save',
      { tool: 'text', content, encoding: 'utf-8', bom: false },
      [...new Set(source.value ? [...props.handles, source.value] : props.handles)],
      dest.grant,
    );
    if (props.cues === cues) {
      emit('saved');
      notice.value = 'Subtitles saved.';
    }
  } catch (e) {
    notice.value = explain(asError(e)).title;
  } finally {
    working.value = false;
  }
}

function loadFromText(text: string, handle?: string) {
  const cues = parseCaptions(text);
  if (!cues.length) {
    notice.value = 'No subtitles were found in this file.';
    return;
  }
  if (cues.length > 10000) {
    notice.value = 'Choose a subtitle file with at most 10,000 lines.';
    return;
  }
  source.value = handle;
  emitCues(cues);
  selected.value = cues[0]?.id ?? null;
  notice.value = '';
}

async function pickFile() {
  if (disabled.value) return;
  const before = props.cues;
  if (before.length && !replacing.value) {
    replacing.value = true;
    return;
  }
  replacing.value = false;
  working.value = true;
  try {
    const [file] = await call('pickFiles', { many: false, kinds: ['file'], only: ['srt', 'vtt', 'ass', 'ssa', 'txt'] });
    if (!file) return;
    const data = await invokeDevTool<{ text: string }>('devtools.open', { encoding: 'auto' }, [file.handle]);
    if (before !== props.cues) {
      notice.value = 'The subtitles changed. Choose the file again.';
      return;
    }
    loadFromText(data.text, file.handle);
  } catch (e) {
    notice.value = explain(asError(e)).title;
  } finally {
    working.value = false;
  }
}

defineExpose({ loadFromText });
</script>

<template>
  <section class="caption-editor" aria-label="Subtitles">
    <div class="caption-head">
      <div>
        <h3 class="caption-title">Subtitles</h3>
        <p class="hint">{{ cues.length ? plural(cues.length, 'line') : 'No subtitles loaded yet.' }}</p>
      </div>
      <div class="caption-actions">
        <button type="button" class="btn quiet" :disabled="disabled" @click="pickFile">Load file</button>
        <button type="button" class="btn quiet" :disabled="disabled || !cues.length" @click="saveAs('srt')">Save SRT</button>
        <button type="button" class="btn quiet" :disabled="disabled || !cues.length" @click="saveAs('vtt')">Save WebVTT</button>
      </div>
    </div>

    <div v-if="replacing" class="row wrap">
      <span>Replace the current lines with subtitles from a file?</span>
      <button type="button" class="btn" @click="replacing = false">Cancel</button>
      <button type="button" class="btn" @click="pickFile">Replace lines</button>
    </div>
    <div class="caption-style-row">
      <label class="row"
        >Style
        <select v-model="lineStyle" class="select" :disabled="disabled">
          <option value="plain">Plain</option>
          <option value="box">Box</option>
          <option value="soft">Soft</option>
          <option value="outline">Outline</option>
        </select>
      </label>
      <label class="row"
        >Place
        <select v-model="linePlace" class="select" :disabled="disabled">
          <option value="bottom">Bottom</option>
          <option value="top">Top</option>
        </select>
      </label>
      <label class="row"
        >Size
        <select v-model="lineSize" class="select" :disabled="disabled">
          <option value="small">Small</option>
          <option value="medium">Medium</option>
          <option value="large">Large</option>
        </select>
      </label>
    </div>

    <div class="caption-find">
      <label class="field grow">
        <span class="field-label">Find</span>
        <input v-model="find" class="input" type="text" :disabled="disabled" placeholder="Find words" />
      </label>
      <label class="field grow">
        <span class="field-label">Replace with</span>
        <input v-model="replace" class="input" type="text" :disabled="disabled" placeholder="Replace with" />
      </label>
      <button type="button" class="btn quiet" :disabled="disabled || !find" @click="doFindReplace">Replace</button>
    </div>

    <p v-if="notice" class="hint" role="status">{{ notice }}</p>
    <p v-if="hasOverlap" class="note warn" role="status">Some subtitles overlap. Move or shorten them before saving.</p>

    <div class="caption-toolbar">
      <button type="button" class="btn quiet" :disabled="disabled" @click="addCue">Add line</button>
      <button type="button" class="btn quiet" :disabled="disabled || !selectedCue" @click="splitSelected">Split</button>
      <button type="button" class="btn quiet" :disabled="disabled || !selectedCue" @click="joinSelected">Join with next</button>
      <button type="button" class="btn quiet" :disabled="disabled || !selectedCue" @click="nudge(-0.2)">Earlier</button>
      <button type="button" class="btn quiet" :disabled="disabled || !selectedCue" @click="nudge(0.2)">Later</button>
    </div>

    <ul class="caption-list" aria-label="Subtitle lines">
      <li
        v-for="cue in ordered"
        :key="cue.id"
        class="caption-item"
        :class="{ selected: cue.id === selected }"
        @click="select(cue.id)"
      >
        <div class="caption-time">
          <label class="field">
            <span class="sr-only">Start time</span>
            <input
              class="input time"
              :value="formatTimeInput(cue.start)"
              :disabled="disabled"
              @focus="select(cue.id)"
              @change="setTime(cue.id, 'start', ($event.target as HTMLInputElement).value)"
            />
          </label>
          <span class="muted">to</span>
          <label class="field">
            <span class="sr-only">End time</span>
            <input
              class="input time"
              :value="formatTimeInput(cue.end)"
              :disabled="disabled"
              @focus="select(cue.id)"
              @change="setTime(cue.id, 'end', ($event.target as HTMLInputElement).value)"
            />
          </label>
          <span v-if="cue.unsure" class="unsure" title="This line may need checking">Check</span>
        </div>
        <label class="field grow">
          <span class="sr-only">Subtitle text</span>
          <textarea
            class="input caption-text"
            rows="2"
            :value="cue.text"
            :disabled="disabled"
            @focus="select(cue.id)"
            @input="update(cue.id, { text: ($event.target as HTMLTextAreaElement).value })"
          ></textarea>
        </label>
        <button
          type="button"
          class="icon-btn"
          :disabled="disabled"
          :aria-label="`Remove subtitle ${formatTimeInput(cue.start)}`"
          @click.stop="removeCue(cue.id)"
        >
          <AppIcon name="close" :size="14" />
        </button>
      </li>
    </ul>
    <p v-if="!cues.length" class="hint">Load a subtitle file, or add a line.</p>
  </section>
</template>

<style scoped>
.caption-editor {
  container-type: inline-size;
  display: grid;
  gap: 10px;
  padding: 16px;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  min-width: 0;
}
.caption-head {
  display: flex;
  justify-content: space-between;
  gap: 12px;
  align-items: start;
  flex-wrap: wrap;
}
.caption-title {
  margin: 0;
  font-size: 15px;
}
.caption-actions,
.caption-toolbar {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
}
.caption-style-row,
.caption-find {
  display: flex;
  gap: 10px;
  align-items: end;
  flex-wrap: wrap;
}
.caption-style-row .row {
  display: grid;
  gap: 4px;
  font-size: 13px;
}
.caption-find .field {
  min-width: 140px;
}
.caption-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: grid;
  gap: 8px;
  max-height: 420px;
  overflow: auto;
}
.caption-item {
  display: grid;
  grid-template-columns: minmax(0, 240px) minmax(0, 1fr) auto;
  gap: 10px;
  align-items: start;
  padding: 10px;
  border: 1px solid var(--line);
  border-radius: var(--r-m);
  background: var(--bg);
}
.caption-item.selected {
  border-color: var(--accent, #5b7cff);
}
.caption-time {
  display: flex;
  gap: 6px;
  align-items: center;
  flex-wrap: wrap;
}
.caption-time .time {
  width: 96px;
}
.caption-text {
  width: 100%;
  resize: vertical;
  min-height: 52px;
}
.unsure {
  font-size: 11px;
  padding: 2px 6px;
  border-radius: 999px;
  background: color-mix(in srgb, #d97706 18%, transparent);
  color: #a35a00;
}
.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
  border: 0;
}
@container (max-width: 500px) {
  .caption-item {
    grid-template-columns: minmax(0, 1fr) auto;
  }
  .caption-item > label {
    grid-column: 1 / -1;
    grid-row: 2;
  }
  .caption-item > button {
    grid-column: 2;
    grid-row: 1;
  }
}
</style>
