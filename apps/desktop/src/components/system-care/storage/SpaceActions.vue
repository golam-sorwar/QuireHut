<script setup lang="ts">
import { computed, inject, onBeforeUnmount, ref, watch } from 'vue';
import type { CareRow } from '@/bindings/CareRow';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { folderControls } from '@/lib/system-care/review';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { call, draw } from '@/lib/bridge';
import { openSearched, openTool } from '@/lib/store';
import { bytes, differs, exact, plural } from '@/lib/format';
import { blockIcon } from '@/lib/system-care/storage/drive';
import TidyDownloads from './TidyDownloads.vue';
import TidyTransfer from './TidyTransfer.vue';
import CareIcon from '../CareIcon.vue';

const props = defineProps<{ mode: 'tidy' | 'shrink' | 'move' | 'large'; context: SystemCareContext; downloads?: CareRow }>();
const emit = defineEmits<{ close: [] }>();
const controls = inject(folderControls, null);
const sorted = ref(true);
const kinds = ['All', 'Downloads', 'Installers', 'Pictures', 'Movies'] as const;
const kind = ref<(typeof kinds)[number]>('All');
const largest = computed(() =>
  (controls?.drive?.rows ?? [])
    .flatMap((row) => (row.largest ?? []).map((file) => ({ ...file, folder: row.name })))
    .filter((file) => {
      if (kind.value === 'Downloads') return file.folder === 'Downloads';
      if (kind.value === 'Installers') return /\.(dmg|pkg|msi|msix|deb|rpm|appinstaller|appimage)$/i.test(file.name);
      if (kind.value === 'Pictures') return blockIcon(file.name) === 'photo';
      if (kind.value === 'Movies') return /\.(mp4|mov|avi|mkv|webm|m4v)$/i.test(file.name);
      return true;
    })
    .sort((a, b) => b.logical - a.logical),
);

const options = [
  { label: 'Compress a PDF', id: 'compress-pdf', icon: 'document' },
  { label: 'Shrink a picture', id: 'compress-image', icon: 'photo' },
  { label: 'Compress a video', id: 'convert-video', icon: 'video' },
];
const pending = ref(false);
const lock = computed(() => pending.value || !props.context.visible || props.context.busy);
type Sample = { name: string; size: number; kind: 'pdf' | 'image' | 'video'; frames?: string[]; detail?: string };
const samples = ref<Sample[]>([]);
const comparison = ref<string[]>([]);
const film = ref(0);
const showingFilm = computed(() => samples.value.some((f) => f.kind === 'video' && f.frames?.length));
function kindOf(file: OpenedFile): Sample['kind'] {
  if (file.info?.type === 'pdf' || /\.pdf$/i.test(file.name)) return 'pdf';
  if (file.info?.type === 'media' || /\.(mp4|mov|avi|mkv|webm|m4v|mpg|mpeg|wmv)$/i.test(file.name)) return 'video';
  return 'image';
}
// Snapshot the broker-rendered pixels only. File handles are released even if the second preview fails.
async function snapshot(file: OpenedFile, sample: Sample) {
  const handle = file.handle;
  sample.frames = [];
  if (sample.kind === 'video') {
    const frames = await call('lookAtMedia', { handle, ask: { look: 'film', count: 5, start: 0, end: 0 } });
    if (
      Array.isArray(frames) &&
      frames.length === 5 &&
      frames.some(Boolean) &&
      frames.every((s) => typeof s === 'string' && (!s || /^data:image\/jpeg;base64,[a-z0-9+/]+=*$/i.test(s)))
    ) {
      sample.frames = frames;
      sample.detail = 'Sampled frames';
    }
    return;
  }
  const pixels = await draw('thumb', { handle, max: 900 });
  const canvas = document.createElement('canvas');
  canvas.width = pixels.width;
  canvas.height = pixels.height;
  const brush = canvas.getContext('2d');
  if (!brush) return;
  brush.putImageData(new ImageData(pixels.data, pixels.width, pixels.height), 0, 0);
  sample.frames = [canvas.toDataURL('image/png')];
  sample.detail = sample.kind === 'pdf' ? 'First page' : pixels.full.join(' × ') + ' px';
}
const difference = computed(() => {
  const [a, b] = samples.value;
  if (!a || !b) return '';
  return a.size === b.size ? 'Same size' : bytes(Math.abs(a.size - b.size)) + (a.size > b.size ? ' smaller' : ' larger');
});
const reason = ref('');
let serial = 0;
watch([() => props.mode, () => props.context.visible, () => props.context.tabId], () => {
  serial++;
  pending.value = false;
  samples.value = [];
  comparison.value = [];
  reason.value = '';
});
onBeforeUnmount(() => {
  serial++;
});
async function compare(visual = false) {
  if (lock.value) return;
  const current = ++serial;
  pending.value = true;
  reason.value = '';
  samples.value = [];
  comparison.value = [];
  film.value = 0;
  try {
    const picked = await call('pickFiles', { many: true, kinds: ['pdf', 'image', 'media'] });
    const handles = picked.map((file) => file.handle).filter(Boolean);
    try {
      if (current !== serial || !picked.length) return;
      if (
        picked.length !== 2 ||
        picked.some((file) => !file.handle || file.error || !Number.isSafeInteger(file.bytes) || file.bytes < 0)
      ) {
        reason.value = 'Choose two local copies.';
        return;
      }
      const pair: Sample[] = picked.map((file) => ({ name: file.name, size: file.bytes, kind: kindOf(file) }));
      if (visual) {
        for (const [index, file] of picked.entries()) {
          await snapshot(file, pair[index]!).catch(() => undefined);
          if (current !== serial) return;
        }
        if (pair.every((f) => f.kind === 'image' && f.frames?.length)) {
          const difference = await call('comparePictures', { left: picked[0]!.handle, right: picked[1]!.handle }).catch(
            () => null,
          );
          if (current !== serial) return;
          if (difference) comparison.value = differs(difference);
        }
      }
      samples.value = pair;
    } finally {
      if (handles.length) await call('forget', { handles });
    }
  } catch {
    if (current === serial) reason.value = 'Could not read the file sizes. Try two local copies.';
  } finally {
    if (current === serial) pending.value = false;
  }
}
const items = computed(() => (sorted.value ? props.downloads?.breakdown : props.downloads?.largest));
</script>
<template>
  <div class="action-view" :data-testid="'sc-space-' + mode">
    <button class="return" @click="emit('close')">‹ Space Map</button>
    <template v-if="mode === 'large'">
      <h3>Largest files</h3>
      <template v-if="!controls?.personal && !controls?.libraries">
        <p>Include local names and sizes from Downloads, Desktop and Documents to see large files. Contents stay closed.</p>
        <button class="primary" :disabled="lock || controls?.mapping" @click="controls?.mapDrive(true)">
          Include these folders
        </button>
      </template>
      <template v-else>
        <p>Up to 12 of the largest file names per included folder. Other files may not be listed.</p>
        <div class="buttons">
          <button v-for="name in kinds" :key="name" :aria-pressed="kind === name" @click="kind = name">{{ name }}</button>
        </div>
        <p v-if="kind === 'Installers'">The file name cannot tell us whether the app was installed.</p>
        <p v-if="!largest.length">No matching names in this reading.</p>
        <div v-for="(file, index) in largest" :key="index" class="entry">
          <CareIcon :name="blockIcon(file.name)" /><bdi :title="file.name">{{ file.name }}</bdi
          ><span>{{ file.folder }}</span
          ><span>{{ bytes(file.logical) }}</span>
        </div>
      </template>
    </template>
    <template v-else-if="mode === 'tidy'">
      <h3>Tidy Downloads</h3>
      <TidyDownloads :context="context" @changed="controls?.mapDrive()">
        <template v-if="downloads && downloads.files">
          <p>Space Map includes subfolders. Only files directly in Downloads can move.</p>
          <div class="buttons">
            <button :aria-pressed="!sorted" @click="sorted = false">Before · largest files</button>
            <button :aria-pressed="sorted" @click="sorted = true">After · by kind</button>
          </div>
          <p v-if="!sorted && downloads.files > (items?.length ?? 0)">Showing the {{ items?.length }} largest names checked.</p>
          <p v-if="downloads.skipped || controls?.drive?.truncated">Some entries were not included.</p>
          <div v-for="(row, index) in items" :key="index" class="entry">
            <CareIcon :name="blockIcon(row.name)" /><bdi>{{ row.name }}</bdi>
            <span v-if="sorted">{{ plural(row.files, 'file') }}</span><span>{{ bytes(row.logical) }}</span>
          </div>
          <div class="buttons">
            <button :disabled="lock" @click="openSearched('batch rename', 'files')">Review names in Files</button>
            <button :disabled="lock" @click="openTool('copy-files')">Copy a group</button>
          </div>
        </template>
      </TidyDownloads>
    </template>
    <template v-else-if="mode === 'shrink'">
      <h3>Shrink instead of delete</h3>
      <p>Save a smaller copy, then check it beside the original.</p>
      <div class="kinds">
        <button v-for="choice in options" :key="choice.id" :disabled="lock" @click="openTool(choice.id)">
          <CareIcon :name="choice.icon" /><span>{{ choice.label }}</span>
        </button>
      </div>
      <div v-if="samples.length" class="comparison">
        <div v-for="(file, index) in samples" :key="index">
          <span>{{ index ? 'Second file' : 'First file' }}</span>
          <bdi :title="file.name">{{ file.name }}</bdi>
          <div v-if="file.frames" class="still">
            <img
              v-if="file.frames[file.kind === 'video' ? film : 0]"
              :src="file.frames[file.kind === 'video' ? film : 0]"
              :alt="'Preview of ' + file.name"
            />
            <small v-else>Preview unavailable</small>
            <small v-if="file.detail">{{ file.detail }}</small>
          </div>
          <strong :title="exact(file.size)">{{ bytes(file.size) }}</strong>
          <meter
            min="0"
            :value="file.size"
            :max="Math.max(...samples.map((s) => s.size), 1)"
            :aria-label="file.name + ' size'"
          ></meter>
        </div>
      </div>
      <label v-if="showingFilm"
        >Frame {{ film + 1 }} of 5 <input v-model.number="film" aria-label="Video preview frame" type="range" min="0" max="4"
      /></label>
      <p role="status">{{ reason || difference }}</p>
      <p v-for="line in comparison" :key="line">{{ line }}</p>
      <div class="buttons">
        <button class="primary" :disabled="lock" @click="compare(true)">
          {{ pending ? 'Checking…' : 'Compare two previews' }}
        </button>
        <button :disabled="lock" @click="compare()">Compare two file sizes</button>
        <button
          v-if="samples.length && samples.every((file) => file.kind === 'pdf')"
          :disabled="lock"
          @click="openTool('compare')"
        >
          Compare PDF pages
        </button>
      </div>
      <p>
        Choose the original first, then its smaller copy. Previews read both files locally. Check the full copy before deciding
        what to keep.
      </p>
    </template>
    <template v-else>
      <h3>Move to another drive or computer</h3>
      <TidyTransfer :context="context" />
      <div class="buttons">
        <button :disabled="lock" @click="openTool('copy-files')">Copy files safely</button>
        <button :disabled="lock" @click="openSearched('offline transfer', 'files')">Prepare or receive a transfer</button>
      </div>
    </template>
  </div>
</template>
<style scoped>
.action-view {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 12px;
  padding: clamp(14px, 1.8cqw, 26px);
  height: 100%;
  min-width: 0;
  box-sizing: border-box;
  overflow: auto;
  background: #021e32a6;
  border: 1px solid #ffffff5e;
  border-radius: 22px;
  color: white;
  font-size: clamp(13px, 1.2cqw, 16px);
  line-height: 1.35;
}
button {
  color: white;
  border: 1px solid #ffffff75;
  padding: 9px 14px;
  border-radius: 13px;
  font: inherit;
  min-width: 0;
}
button:hover {
  background: #ffffff21;
}
button.primary,
button[aria-pressed='true'] {
  color: #043853;
  background: white;
}
button.return {
  border: none;
  padding: 0 6px 4px 0;
  color: #e0ffff;
}
button:disabled {
  opacity: 0.55;
}
h3,
p {
  color: white;
  margin: 0;
}
h3 {
  font-size: clamp(19px, 2.1cqw, 31px);
  letter-spacing: -0.03em;
}
.buttons,
.entry {
  display: flex;
  gap: 9px;
  align-items: center;
}
.buttons {
  flex-wrap: wrap;
}
.entry {
  width: 100%;
  border-bottom: 1px solid #ffffff26;
  padding-bottom: 7px;
}
.entry :deep(img) {
  width: clamp(36px, 4cqw, 64px);
}
bdi {
  display: block;
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 100%;
}
.kinds,
.comparison {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 10px;
  width: 100%;
}
.kinds button {
  padding: 10px;
  display: grid;
  justify-items: center;
  align-content: start;
  gap: 9px;
}
.kinds :deep(img) {
  width: min(90%, 9cqw, 110px);
}
.comparison {
  grid-template-columns: repeat(2, minmax(0, 1fr));
}
.comparison div {
  display: grid;
  gap: 4px;
  min-width: 0;
}
.comparison .still {
  background: #031b32a1;
  border-radius: 14px;
  padding: 8px;
  justify-items: center;
  align-content: center;
  min-height: clamp(110px, 22vh, 280px);
}
.still img {
  width: 100%;
  height: clamp(100px, 20vh, 260px);
  object-fit: contain;
}
.comparison strong {
  font-size: 21px;
}
meter {
  width: 100%;
}
</style>
