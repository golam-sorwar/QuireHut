<script setup lang="ts">
import { settings } from '@/lib/store';
import { reviewAccess } from '@/lib/system-care/review';
import { computed, inject, onBeforeUnmount, ref, watch } from 'vue';
import type { CareTidyItem } from '@/bindings/CareTidyItem';
import type { CareTidyPreview } from '@/bindings/CareTidyPreview';
import type { CareTidyResult } from '@/bindings/CareTidyResult';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { call } from '@/lib/bridge';
import { bytes, plural } from '@/lib/format';
import { blockIcon } from '@/lib/system-care/storage/drive';
import CareIcon from '../CareIcon.vue';

const props = defineProps<{ context: SystemCareContext; historyOnly?: boolean }>();
const emit = defineEmits<{ changed: [] }>();
const permissions = inject(reviewAccess, null);
const withheld = computed(() => props.context.snapshot?.platform === 'macos' && settings.careFolderChoice !== true);
const preview = ref<CareTidyPreview>();
const history = ref<CareTidyResult[]>();
const undo = ref<CareTidyResult>();
const receipt = ref<CareTidyResult>();
const selected = ref<string[]>([]);
const confirming = ref(false);
const byName = ref(false);
const busy = ref('');
const error = ref('');
let serial = 0;
const locked = computed(() => Boolean(busy.value) || !props.context.visible || props.context.busy);
const rows = computed(() => {
  const items = undo.value?.items ?? preview.value?.items ?? [];
  return [...items].sort((a, b) => (!byName.value && a.folder.localeCompare(b.folder)) || a.name.localeCompare(b.name));
});
function eligible(file: CareTidyItem) {
  return file.status === (undo.value ? 'moved' : 'ready');
}
const chosen = computed(() => rows.value.filter((f) => eligible(f) && selected.value.includes(f.id)));
const folders = computed(() =>
  [...new Set(rows.value.filter(eligible).map((row) => row.folder))].map((name) => {
    const ids = rows.value.filter((f) => f.folder === name && eligible(f)).map((f) => f.id);
    return { name, ids, all: ids.every((id) => selected.value.includes(id)) };
  }),
);
function chooseFolder(ids: string[], remove: boolean) {
  if (locked.value || confirming.value || !preview.value) return;
  selected.value = remove ? selected.value.filter((id) => !ids.includes(id)) : [...new Set([...selected.value, ...ids])];
}
const summary = computed(
  () => plural(chosen.value.length, 'file') + ' · ' + bytes(chosen.value.reduce((sum, f) => sum + f.bytes, 0)),
);
const outcome: Record<CareTidyItem['status'], string> = {
  moved: 'Moved',
  restored: 'Returned',
  ready: 'Ready',
  changed: 'Changed or unavailable',
  conflict: 'Name already in use',
  unverified: 'Check both folders',
  protected: 'Protected or open',
};

function dismiss(plan: string) {
  void call('careTidyDismiss', { plan }).catch(() => undefined);
}
function clear() {
  serial++;
  if (preview.value?.plan) dismiss(preview.value.plan);
  preview.value = undo.value = receipt.value = history.value = undefined;
  selected.value = [];
  confirming.value = false;
  busy.value = error.value = '';
}
watch(withheld, clear, { flush: 'sync' });
watch([() => props.context.visible, () => props.context.tabId, () => props.historyOnly], clear);
onBeforeUnmount(clear);

async function open(mode: 'preview' | 'history') {
  if (withheld.value || locked.value || (props.historyOnly && mode === 'preview')) return;
  clear();
  const ticket = serial;
  busy.value = mode === 'preview' ? 'Checking Downloads…' : 'Checking earlier moves…';
  try {
    if (mode === 'preview') {
      const reading = await call('careTidyPreview');
      if (ticket === serial) preview.value = reading;
      else if (reading.plan) dismiss(reading.plan);
    } else {
      const result = await call('careTidyHistory');
      if (ticket === serial) history.value = result.batches;
    }
  } catch {
    if (ticket === serial)
      error.value =
        mode === 'preview'
          ? 'Could not check your local Downloads folder. It may be shared or unavailable.'
          : 'Could not verify earlier moves. Reconnect your original Downloads folder and try again.';
  } finally {
    if (ticket === serial) busy.value = '';
  }
}

function reviewUndo(row: CareTidyResult) {
  if (locked.value) return;
  clear();
  undo.value = row;
}

function reviewBatch() {
  if (!undo.value || locked.value || !rows.value.every(eligible)) return;
  selected.value = rows.value.map((f) => f.id);
  confirming.value = true;
}

async function apply() {
  if (locked.value || !confirming.value || !chosen.value.length) return;
  const items = chosen.value.map((f) => f.id);
  const batch = undo.value?.batch;
  const plan = preview.value?.plan;
  if (!batch && !plan) return;
  const ticket = serial;
  busy.value = batch ? 'Returning files…' : 'Moving files…';
  try {
    const result = batch ? await call('careTidyUndo', { batch, items }) : await call('careTidyApply', { plan: plan!, items });
    if (ticket !== serial) return;
    preview.value = undefined; // The broker consumes a preview exactly once.
    clear();
    receipt.value = result;
    emit('changed');
  } catch {
    if (ticket !== serial) return;
    clear();
    error.value = 'Could not finish. Check earlier moves before trying again.';
  }
}
</script>
<template>
  <section class="tidy" :class="{ recovery: historyOnly }" aria-label="Organise Downloads">
    <p v-if="busy || error" role="status">{{ busy || error }}</p>
    <template v-if="withheld">
      <p>
        To organise Downloads or check earlier moves, allow personal folders in Privacy → Permissions. Your undo records stay
        saved.
      </p>
      <button v-if="permissions" :disabled="locked" @click="permissions()">Review permissions</button>
    </template>
    <template v-else-if="preview || undo">
      <p v-if="confirming">{{ undo ? 'Return these files to Downloads?' : 'Move these files into folders in Downloads?' }}</p>
      <p v-else-if="undo">Choose files to return to Downloads. Empty folders will stay.</p>
      <p v-else-if="!rows.length">No eligible files found at the top of Downloads.</p>
      <p v-else>Choose files to organise. The originals move into folders inside Downloads.</p>
      <div v-if="rows.length && !confirming" class="actions">
        <button :disabled="locked" :aria-pressed="!byName" @click="byName = false">By kind</button>
        <button :disabled="locked" :aria-pressed="byName" @click="byName = true">By name</button>
      </div>
      <div v-if="preview && !byName && !confirming && folders.length" class="actions">
        <button
          v-for="group in folders"
          :key="group.name"
          :disabled="locked"
          :aria-pressed="group.all"
          @click="chooseFolder(group.ids, group.all)"
        >
          {{ group.all ? 'Clear' : 'Select' }} {{ group.name }} · {{ group.ids.length }}
        </button>
      </div>
      <div v-if="rows.length" class="files">
        <label v-for="file in confirming ? chosen : rows" :key="file.id" class="file">
          <input
            v-if="!confirming"
            v-model="selected"
            type="checkbox"
            :value="file.id"
            :disabled="locked || !eligible(file)"
            :aria-label="(undo ? 'Return ' : 'Move ') + file.name"
          />
          <CareIcon :name="blockIcon(file.name)" />
          <span>
            <bdi>{{ file.name }}</bdi>
            <small v-if="!eligible(file)">{{ outcome[file.status] }}</small>
            <small v-else>{{
              undo ? 'Downloads/' + file.folder + ' → Downloads' : 'Downloads → Downloads/' + file.folder
            }}</small>
          </span>
          <span>{{ bytes(file.bytes) }}</span>
        </label>
      </div>
      <small v-if="!confirming && preview && (preview.skipped || preview.limited)">
        {{ preview.limited ? 'Partial list. ' : '' }}{{ preview.skipped }} entries skipped. Shared, open or unsupported files may
        be excluded.
      </small>
      <small v-if="confirming && !undo"
        >Creates missing folders. Undo in Safety Net leaves empty folders. Names and locations stay on this device for
        undo.</small
      >
      <small v-if="confirming">Existing names are never replaced. Changed files are skipped.</small>
      <div class="actions">
        <span v-if="rows.length" aria-live="polite">{{ summary }}</span>
        <button v-if="rows.length && !confirming" class="primary" :disabled="locked || !chosen.length" @click="confirming = true">
          Review selection
        </button>
        <button v-if="undo && rows.length > 1 && rows.every(eligible) && !confirming" :disabled="locked" @click="reviewBatch">
          Review whole batch
        </button>
        <button v-if="confirming" class="primary" :disabled="locked || !chosen.length" @click="apply">
          {{ undo ? 'Return' : 'Move' }} {{ plural(chosen.length, 'file') }}
        </button>
        <button v-if="confirming" :disabled="!!busy" @click="confirming = false">Edit selection</button>
        <button :disabled="!!busy" @click="clear">Cancel</button>
      </div>
    </template>
    <template v-else-if="receipt">
      <p role="status">Results in Downloads</p>
      <div class="files">
        <div v-for="file in receipt.items" :key="file.id" class="file">
          <CareIcon :name="blockIcon(file.name)" />
          <bdi>{{ file.name }}</bdi><span>{{ outcome[file.status] }}</span>
        </div>
      </div>
      <div class="actions">
        <button
          v-if="receipt.items.some((f) => f.status === 'moved')"
          class="primary"
          :disabled="locked"
          @click="reviewUndo(receipt)"
        >
          Review undo
        </button>
        <button :disabled="locked" @click="open('history')">Earlier moves</button>
        <button @click="clear">Done</button>
      </div>
    </template>
    <template v-else-if="history">
      <p v-if="!history.length">No Downloads moves to undo.</p>
      <div v-else class="files">
        <button v-for="batch in history" :key="batch.batch" class="file" :disabled="locked" @click="reviewUndo(batch)">
          <CareIcon name="safety" />
          <span>{{ new Date(batch.when).toLocaleString() }} · {{ plural(batch.items.length, 'file') }}</span>
          <span>Review undo</span>
        </button>
      </div>
      <button @click="clear">Close</button>
    </template>
    <template v-else-if="!busy">
      <p v-if="!historyOnly">
        Group local documents, pictures, videos and music by type. Only names and file details are checked.
      </p>
      <div class="actions">
        <button v-if="!historyOnly" class="primary" :disabled="locked" @click="open('preview')">
          <CareIcon name="folder" /> Choose files in Downloads
        </button>
        <button :disabled="locked" @click="open('history')">
          <CareIcon name="safety" /> {{ historyOnly ? 'Review Downloads moves' : 'Earlier moves' }}
        </button>
      </div>
      <slot />
    </template>
  </section>
</template>
<style scoped>
.tidy {
  display: flex;
  flex-direction: column;
  gap: 10px;
  align-items: flex-start;
  width: 100%;
  min-width: 0;
  color: white;
  font-size: clamp(13px, 1.2cqw, 16px);
  line-height: 1.35;
}
p {
  margin: 0;
  color: inherit;
}
.actions,
button,
.file {
  display: flex;
  align-items: center;
  gap: 9px;
  min-width: 0;
}
.actions {
  flex-wrap: wrap;
}
button {
  color: white;
  border: 1px solid #ffffff85;
  background: #031e3433;
  padding: 8px 12px;
  font: inherit;
  border-radius: 13px;
}
button:hover:not(:disabled),
.file:hover {
  background: #ffffff21;
}
button.primary,
button[aria-pressed='true'],
button.primary:hover:not(:disabled) {
  color: #043853;
  background: white;
}
button:disabled {
  opacity: 0.55;
}
.files {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 5px;
  width: 100%;
  max-height: clamp(144px, 36vh, 340px);
  overflow: auto;
  flex: none;
}
.file {
  padding: 8px 10px;
  background: #ffffff12;
  text-align: start;
  border-radius: 11px;
}
.file > :last-child {
  margin-inline-start: auto;
  flex-shrink: 0;
  max-width: 40%;
  overflow-wrap: anywhere;
}
.file > span:has(bdi),
bdi {
  min-width: 0;
  overflow-wrap: anywhere;
  white-space: pre-wrap;
}
small {
  display: block;
  color: #d5faff;
  font-size: 0.91em;
}
.care-object {
  width: 27px;
}
input {
  width: 18px;
  height: 18px;
  flex: none;
  accent-color: #77ffce;
}
.recovery {
  color: inherit;
}
.recovery button,
.recovery .file {
  color: inherit;
  background: var(--canvas);
  border-color: var(--line);
}
.recovery button.primary,
.recovery button[aria-pressed='true'],
.recovery button:hover:not(:disabled),
.recovery .file:hover {
  color: var(--tint-ink);
  background: var(--tint);
  border-color: var(--action);
}
.recovery small {
  color: var(--muted);
}
.recovery input {
  accent-color: var(--action);
}
</style>
