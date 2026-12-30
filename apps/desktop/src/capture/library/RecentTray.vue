<script setup lang="ts">
import { computed } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import EmptyScreen from '@/components/work/EmptyScreen.vue';
import { duration } from '@/lib/capture';
import { bytes } from '@/lib/format';
import { isFavourite, tagsOf } from './meta';
import type { CaptureTakes } from '../takes';

const open = defineModel<boolean>('open', { default: true });
const props = withDefaults(
  defineProps<{
    takes: CaptureTakes;
    of?: string;
    tag?: string;
    query?: string;
    selected?: string;
    loading?: boolean;
  }>(),
  { of: 'all', tag: '', query: '', selected: '', loading: false },
);
const emit = defineEmits<{ select: [take: string] }>();

const guide = (label: string) => /scroll/i.test(label);

function matches(label: string, kind: 'screenshot' | 'recording', take: string): boolean {
  const words = props.query.trim().toLowerCase();
  if (words && !(label + ' ' + take + ' ' + tagsOf(take).join(' ')).toLowerCase().includes(words)) return false;
  if (props.tag) return tagsOf(take).includes(props.tag);
  if (props.of === 'pictures') return kind === 'screenshot';
  if (props.of === 'videos') return kind === 'recording';
  if (props.of === 'guides') return guide(label);
  if (props.of === 'favourites') return isFavourite(take);
  return true;
}

const session = computed(() => props.takes.sessionTakes.filter((item) => matches(item.label, item.kind, item.take)));
const disk = computed(() =>
  props.takes.diskTakes.filter(
    (item) =>
      !props.takes.sessionTakes.some((s) => s.take === item.take) &&
      matches(item.label || (item.kind === 'screenshot' ? 'Screenshot' : 'Recording'), item.kind, item.take),
  ),
);
const shown = computed(() => session.value.length + disk.value.length);
const allShown = computed(() => props.takes.sessionTakes.length + props.takes.diskTakes.length > 0);
const loading = computed(() => props.loading && !allShown.value);
const title = computed(() => {
  if (props.query.trim()) return 'Search';
  if (props.tag) return props.tag;
  return (
    {
      all: 'All captures',
      pictures: 'Pictures',
      videos: 'Videos',
      guides: 'Guides',
      favourites: 'Favourites',
      unsaved: 'Unsaved',
    }[props.of] ?? 'All captures'
  );
});
</script>

<template>
  <section v-show="open" class="tray inbox" aria-label="Capture library" data-testid="recent-tray">
    <div class="tray-head row head">
      <h2 class="clip grow">{{ title }}</h2>
      <span class="muted num" role="status">{{ shown }}</span>
      <button
        v-if="takes.sessionTakes.some((t) => t.status !== 'saved')"
        type="button"
        class="btn quiet"
        data-testid="save-all"
        @click="takes.saveAllUnsaved"
      >
        Save all unsaved
      </button>
    </div>
    <div class="scroll pane">
      <EmptyScreen v-if="loading" kind="loading" sentence="Checking saved captures…" />
      <EmptyScreen
        v-else-if="!shown"
        :kind="props.takes.sessionTakes.length || props.takes.diskTakes.length ? 'nothing' : 'empty'"
        :sentence="props.takes.sessionTakes.length || props.takes.diskTakes.length ? 'No captures here.' : 'No captures yet.'"
        :detail="
          props.takes.sessionTakes.length || props.takes.diskTakes.length
            ? 'Choose another place or clear the search.'
            : 'Choose a tool above or New capture to take a picture or record your screen.'
        "
      />
      <template v-else>
        <p class="muted small info">
          Unsaved captures stay in QuireHut’s local cache until you save or discard them.
          <template v-if="takes.storageStatus?.freeBytes">
            · {{ bytes(takes.storageStatus.freeBytes) }} free on temporary drive
          </template>
        </p>
        <ul class="tray-list">
          <li
            v-for="item in session"
            :key="item.take"
            class="tray-item"
            :class="{ chosen: selected === item.take }"
            :data-testid="`take-${item.take}`"
          >
            <button
              type="button"
              class="pick"
              :aria-label="`Choose ${item.label}`"
              :aria-pressed="selected === item.take"
              @click="emit('select', item.take)"
              @dblclick="takes.openTake(item)"
            >
              <span class="mark" :class="item.kind" aria-hidden="true"
                ><AppIcon :name="item.kind === 'recording' ? 'video' : guide(item.label) ? 'layers' : 'image'" :size="18"
              /></span>
              <span class="tray-meta">
                <strong class="clip">{{ item.label }}</strong>
                <span class="row wrap facts">
                  <span class="pill" :class="item.status">{{ item.status }}</span>
                  <span v-if="item.width && item.height" class="muted num">{{ item.width }} × {{ item.height }}</span>
                  <span v-else-if="item.durationMs" class="muted num">{{ duration(item.durationMs) }}</span>
                  <span v-if="item.bytes" class="muted num">{{ bytes(item.bytes) }}</span>
                  <span v-if="isFavourite(item.take)" class="star" aria-label="Favourite"
                    ><AppIcon name="star" :size="13"
                  /></span>
                </span>
              </span>
            </button>
            <div class="row wrap actions">
              <button type="button" class="btn" @click="takes.openTake(item)">Open</button>
              <button type="button" class="btn" @click="takes.copyTake(item.take, item.kind === 'recording')">
                {{ item.kind === 'screenshot' ? 'Copy' : 'Copy file' }}
              </button>
              <button type="button" class="btn" :disabled="takes.savingTakes.has(item.take)" @click="takes.saveTake(item.take)">
                Save…
              </button>
              <button type="button" class="btn quiet" @click="takes.askDiscard(item.take)">Discard</button>
            </div>
          </li>
          <li v-for="item in disk" :key="item.take" class="tray-item" :data-testid="`take-${item.take}`">
            <button
              type="button"
              class="pick"
              :aria-label="`Choose ${item.label || (item.kind === 'screenshot' ? 'Screenshot' : 'Recording')}`"
              :aria-pressed="selected === item.take"
              @click="emit('select', item.take)"
            >
              <span class="mark" :class="item.kind" aria-hidden="true"
                ><AppIcon :name="item.kind === 'recording' ? 'video' : 'image'" :size="18"
              /></span>
              <span class="tray-meta">
                <strong class="clip">{{ item.label || (item.kind === 'screenshot' ? 'Screenshot' : 'Recording') }}</strong>
                <span class="row wrap facts">
                  <span class="pill" :class="item.status">{{ item.status }}</span>
                  <span v-if="item.bytes" class="muted num">{{ bytes(item.bytes) }}</span>
                  <span v-if="isFavourite(item.take)" class="star" aria-label="Favourite"
                    ><AppIcon name="star" :size="13"
                  /></span>
                </span>
              </span>
            </button>
            <div class="row wrap actions">
              <button type="button" class="btn" @click="takes.openRecoveredTake(item)">Recover</button>
              <button type="button" class="btn quiet" @click="takes.askDiscard(item.take)">Discard</button>
            </div>
          </li>
        </ul>
      </template>
    </div>
  </section>
</template>

<style scoped>
.inbox {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
  min-width: 0;
  background: var(--panel);
  border-left: 1px solid var(--line);
}
.head {
  min-height: 48px;
  padding: 4px 8px 4px 16px;
  gap: 6px;
  border-bottom: 1px solid var(--line);
}
h2 {
  font-size: 14px;
}
.pane {
  flex: 1;
  min-height: 0;
  padding: 8px;
}
.info {
  margin: 4px 8px 8px;
  font-size: 12px;
  line-height: 1.45;
}
.tray-list {
  display: grid;
  gap: 4px;
  margin: 0;
  padding: 0;
}
.tray-item {
  padding: 4px;
  border: 1px solid transparent;
  border-radius: var(--r);
}
.tray-item:hover {
  background: var(--sunken);
}
.tray-item.chosen {
  background: var(--light);
  border-color: color-mix(in srgb, var(--accent), transparent 60%);
}
.pick {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  width: 100%;
  padding: 6px 8px;
  text-align: left;
  border-radius: var(--r-s);
}
.mark {
  display: grid;
  place-items: center;
  flex: none;
  width: 30px;
  height: 30px;
  border-radius: var(--r-s);
  background: var(--light);
  color: var(--accent);
}
.mark.recording {
  background: var(--danger-tint);
  color: var(--danger);
}
.tray-meta {
  display: grid;
  gap: 3px;
  min-width: 0;
  flex: 1;
}
.tray-meta strong {
  font-size: 13px;
}
.facts {
  gap: 6px;
  font-size: 12px;
}
.wrap {
  flex-wrap: wrap;
}
.actions {
  gap: 4px;
  padding: 0 4px 4px 48px;
}
.actions .btn {
  min-height: 28px;
  padding: 0 9px;
  font-size: 12px;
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
.star {
  display: inline-flex;
  color: var(--warn);
}
.small {
  font-size: 12px;
}
</style>
