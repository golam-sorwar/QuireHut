<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { duration } from '@/lib/capture';
import { bytes } from '@/lib/format';
import type { CaptureTakes } from '../takes';

const props = defineProps<{ takes: CaptureTakes; take: string; canPin?: boolean }>();
const emit = defineEmits<{
  mark: [take: string];
  frame: [take: string];
  redact: [take: string];
  pin: [take: string];
}>();
const set = computed(() => props.takes.sessionTakes.find((item) => item.take === props.take));
const disk = computed(() =>
  props.takes.diskTakes.find((item) => item.take === props.take && !props.takes.sessionTakes.some((s) => s.take === item.take)),
);
const kind = computed(() => set.value?.kind ?? disk.value?.kind ?? 'screenshot');
const label = computed(() => set.value?.label || disk.value?.label || (kind.value === 'recording' ? 'Recording' : 'Screenshot'));
const status = computed(() => set.value?.status ?? disk.value?.status ?? 'unsaved');
const width = computed(() => set.value?.width ?? disk.value?.width ?? 0);
const height = computed(() => set.value?.height ?? disk.value?.height ?? 0);
const durationMs = computed(() => set.value?.durationMs ?? disk.value?.durationMs ?? 0);
const size = computed(() => set.value?.bytes ?? disk.value?.bytes ?? 0);
const meta = computed(() => props.takes.metaOf(props.take));
const favourite = computed(() => meta.value.favourite);
const tags = computed(() => meta.value.tags);
const customTitle = computed(() => meta.value.title);
const titleDraft = ref(customTitle.value);
watch(customTitle, (value) => {
  if (value !== titleDraft.value.trim()) titleDraft.value = value;
});
const displayLabel = computed(() => customTitle.value || label.value);
const newTag = ref('');

function add() {
  if (props.takes.addTag(props.take, newTag.value)) newTag.value = '';
}
function saveTitle() {
  const value = titleDraft.value.trim();
  titleDraft.value = value;
  props.takes.setTitle(props.take, value);
}
</script>

<template>
  <div class="chosen stack">
    <div class="row title">
      <span class="mark" :class="kind" aria-hidden="true"
        ><AppIcon :name="kind === 'recording' ? 'video' : /scroll/i.test(label) ? 'layers' : 'image'" :size="18"
      /></span>
      <div class="grow">
        <strong class="clip" :title="displayLabel">{{ displayLabel }}</strong>
        <p class="muted small">
          <span class="pill" :class="status">{{ status }}</span>
          <template v-if="width && height"> · {{ width }} × {{ height }}</template>
          <template v-else-if="durationMs"> · {{ duration(durationMs) }}</template>
          <template v-if="size"> · {{ bytes(size) }}</template>
        </p>
      </div>
      <button
        type="button"
        class="btn quiet icon-btn"
        :aria-label="favourite ? 'Remove from favourites' : 'Add to favourites'"
        :title="favourite ? 'Remove from favourites' : 'Add to favourites'"
        :aria-pressed="favourite"
        @click="takes.toggleFavourite(take)"
      >
        <AppIcon name="star" :size="18" />
      </button>
    </div>

    <template v-if="set">
      <div class="row wrap actions">
        <button v-if="set.kind === 'screenshot'" type="button" class="btn" @click="takes.openTake(set)">
          <AppIcon name="search" :size="16" />Inspect
        </button>
        <button v-else type="button" class="btn" @click="takes.openTake(set)"><AppIcon name="play" :size="16" />Open</button>
        <button v-if="set.kind === 'screenshot'" type="button" class="btn" @click="emit('mark', set.take)">Mark</button>
        <button v-if="set.kind === 'screenshot'" type="button" class="btn" @click="emit('frame', set.take)">Frame</button>
        <button v-if="set.kind === 'screenshot'" type="button" class="btn" @click="emit('redact', set.take)">
          Cover private data
        </button>
        <button v-if="set.kind === 'screenshot' && canPin" type="button" class="btn" @click="emit('pin', set.take)">Pin</button>
        <button type="button" class="btn" :disabled="takes.savingTakes.has(set.take)" @click="takes.saveTake(set.take)">
          Save…
        </button>
        <button type="button" class="btn" @click="takes.copyTake(set.take, set.kind === 'recording')">Copy</button>
        <button type="button" class="btn quiet" @click="takes.askDiscard(set.take)">Discard</button>
      </div>
    </template>
    <template v-else-if="disk">
      <div class="row wrap actions">
        <button type="button" class="btn" @click="takes.openRecoveredTake(disk)">Recover</button>
        <button type="button" class="btn quiet" @click="takes.askDiscard(disk.take)">Discard</button>
      </div>
    </template>

    <label class="stack tag-entry">
      <span class="muted small">Title</span>
      <input
        v-model="titleDraft"
        class="input grow"
        type="text"
        maxlength="200"
        placeholder="Add a title"
        aria-label="Title for this capture"
        @change="saveTitle"
        @blur="saveTitle"
        @keydown.enter.prevent="saveTitle"
      />
    </label>
    <label class="stack tag-entry">
      <span class="muted small">Tags</span>
      <div class="row">
        <input
          v-model="newTag"
          class="input grow"
          type="text"
          maxlength="32"
          placeholder="Add a tag"
          aria-label="Add a tag to this capture"
          @keydown.enter.prevent="add"
        />
        <button type="button" class="btn" :disabled="!newTag.trim() || tags.length >= 20" @click="add">Add</button>
      </div>
    </label>
    <div v-if="tags.length" class="row wrap">
      <span v-for="tag in tags" :key="tag" class="chip row">
        {{ tag }}
        <button
          type="button"
          class="icon-btn"
          :aria-label="`Remove tag ${tag}`"
          :title="`Remove tag ${tag}`"
          @click="takes.removeTag(take, tag)"
        >
          <AppIcon name="close" :size="12" />
        </button>
      </span>
    </div>
    <p v-else class="muted small">No tags on this capture.</p>
  </div>
</template>

<style scoped>
.chosen {
  gap: 14px;
}
.title {
  align-items: flex-start;
  gap: 10px;
}
.mark {
  display: grid;
  place-items: center;
  flex: none;
  width: 34px;
  height: 34px;
  border-radius: var(--r);
  background: var(--light);
  color: var(--accent);
}
.mark.recording {
  background: var(--danger-tint);
  color: var(--danger);
}
.title .icon-btn {
  width: 32px;
  height: 32px;
  padding: 0;
}
.title strong {
  display: block;
  font-size: 14px;
}
.small {
  font-size: 12px;
}
.wrap {
  flex-wrap: wrap;
}
.actions {
  gap: 6px;
}
.pill {
  display: inline-block;
  padding: 1px 6px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 600;
  text-transform: capitalize;
  background: var(--sunken);
  color: var(--ink);
}
.pill.saved {
  background: var(--tint);
  color: var(--tint-ink);
}
.pill.unsaved,
.pill.recoverable {
  background: var(--warn-tint);
  color: var(--warn);
}
.pill.incomplete {
  background: var(--danger-tint);
  color: var(--danger);
}
.chip {
  gap: 2px;
  padding: 0 2px 0 8px;
  font-size: 12px;
  color: var(--muted);
  background: var(--sunken);
  border-radius: 6px;
}
.chip .icon-btn {
  width: 22px;
  height: 22px;
}
.tag-entry .input {
  min-height: 30px;
  padding: 0 8px;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--panel);
}
</style>
