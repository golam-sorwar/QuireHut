<script setup lang="ts">
/** The files that splitting would make, and the empty pages that separate them. */
import { computed, onUnmounted, ref, shallowRef, watch } from 'vue';
import type { EmptyPage } from '@/bindings/EmptyPage';
import type { FfError } from '@/bindings/FfError';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { PdfInfo } from '@/bindings/PdfInfo';
import type { Session } from '@/bindings/Session';
import type { SplitBy } from '@/bindings/SplitBy';
import type { SplitPart } from '@/bindings/SplitPart';
import { asError, call } from '@/lib/bridge';
import { pagesText } from '@/lib/print';
import { explain, plural, stem } from '@/lib/format';
import { forget } from '@/lib/tiles';
import TileSurface from './TileSurface.vue';
const props = defineProps<{ file: OpenedFile; rule: SplitBy; single: boolean; one?: boolean; draft?: Session }>();
const ready = defineModel<boolean>('ready', { default: false });
const emit = defineEmits<{ select: [pages: number[]] }>();
const offset = ref(0);
const papers = computed(() => (props.draft?.info.type === 'pdf' ? props.draft.info.pages : []));
const chosen = computed(() =>
  props.rule.by === 'ranges' && !working.value ? new Set(parts.value.flatMap((p) => p.pages)) : new Set<number>(),
);
/** Empty pages that do not separate anything. */
const keep = defineModel<number[]>({ default: () => [] });
const parts = shallowRef<SplitPart[]>([]),
  error = shallowRef<FfError | null>(null),
  working = ref(false),
  session = shallowRef<Session | null>(null),
  empty = shallowRef<EmptyPage[]>([]);
const info = computed(() => (session.value?.info as PdfInfo | undefined)?.pages ?? []);
const separators = computed(() => {
  const most = props.rule.by === 'blank-pages' ? (props.rule.ink ?? 0.0005) : 0;
  return empty.value.filter((e) => e.ink < most);
});
let round = 0,
  timer = 0,
  gone = false;
async function plan() {
  const mine = ++round;
  working.value = true;
  try {
    const p = await call('splitPlan', { handle: props.file.handle, rule: props.rule });
    if (mine !== round) return;
    parts.value = p;
    ready.value = p.length > 0;
    error.value = null;
  } catch (e) {
    if (mine !== round) return;
    parts.value = [];
    error.value = asError(e);
  } finally {
    if (mine === round) working.value = false;
  }
}
let owned: string | undefined;
function close() {
  const s = session.value;
  session.value = null;
  empty.value = [];
  if (!s || s.session !== owned) return;
  owned = undefined;
  forget(s.session);
  void call('close', { session: s.session }).catch(() => undefined);
}
watch(
  () => [props.file.handle, JSON.stringify(props.rule)],
  () => {
    clearTimeout(timer);
    round++;
    ready.value = false;
    working.value = true;
    timer = window.setTimeout(() => void plan(), 350);
  },
  { immediate: true },
);
watch(
  [() => props.file.handle, () => props.rule.by === 'blank-pages' && props.single],
  async ([handle, wanted], _, onCleanup) => {
    close();
    let cancelled = false;
    onCleanup(() => {
      cancelled = true;
    });
    if (!wanted) return;
    try {
      const borrowed = props.draft;
      const s = borrowed ?? (await call('open', { handle }));
      if (gone || cancelled) {
        if (borrowed) return;
        void call('close', { session: s.session }).catch(() => undefined);
        return;
      }
      if (!borrowed) owned = s.session;
      session.value = s;
      const d = await call('details', { session: s.session, what: 'blank' });
      if (session.value === s) empty.value = d.blank;
    } catch (e) {
      if (!cancelled) error.value = asError(e);
    }
  },
  { immediate: true },
);
onUnmounted(() => {
  gone = true;
  ready.value = false;
  round++;
  clearTimeout(timer);
  close();
});
// A thumbnail toggles one page. Only the range field can preserve several pages per file or a repeated page.
const grouped = computed(
  () =>
    props.rule.by === 'ranges' &&
    ((!props.one && parts.value.some((p) => p.pages.length > 1)) ||
      parts.value.reduce((sum, p) => sum + p.pages.length, 0) !== chosen.value.size),
);
function select(page: number) {
  const pages = Array.from(chosen.value);
  const next = pages.includes(page) ? pages.filter((p) => p !== page) : [...pages, page];
  emit('select', next);
}
const flip = (page: number) => {
  keep.value = keep.value.includes(page) ? keep.value.filter((p) => p !== page) : [...keep.value, page];
};
</script>
<template>
  <section class="plan" aria-label="Files this makes">
    <template v-if="draft && papers.length">
      <div class="row">
        <button type="button" class="btn" aria-label="Previous thumbnails" :disabled="offset === 0" @click="offset -= 4">
          ‹
        </button>
        <span class="grow">{{ offset + 1 }}–{{ Math.min(offset + 4, papers.length) }} of {{ papers.length }}</span>
        <button
          type="button"
          class="btn"
          aria-label="Next thumbnails"
          :disabled="offset + 4 >= papers.length"
          @click="offset += 4"
        >
          ›
        </button>
      </div>
      <p v-if="grouped" class="hint">Edit the ranges below to change grouped or repeated pages.</p>
      <div class="thumbs">
        <button
          v-for="(paper, i) in papers.slice(offset, offset + 4)"
          :key="offset + i"
          type="button"
          :aria-label="'Select page ' + (offset + i + 1)"
          :aria-pressed="chosen.has(offset + i)"
          :disabled="working || grouped || (!!error && rule.by === 'ranges' && rule.ranges.some((r) => r.trim()))"
          @click="select(offset + i)"
        >
          <TileSurface
            :session="draft.session"
            :version="draft.version"
            :page="offset + i"
            :width="paper.width"
            :height="paper.height"
            :zoom="Math.min(48 / paper.width, 62 / paper.height)"
            :label="'Page ' + (offset + i + 1)"
          />
          {{ offset + i + 1 }}
        </button>
      </div>
    </template>
    <h3>{{ working ? 'Working out the files…' : plural(parts.length, 'file') }}</h3>
    <p v-if="error && !working" class="bad" role="alert">{{ explain(error).next }}</p>
    <ol v-else class="scroll" :class="{ working }">
      <li v-for="(p, i) in parts.slice(0, 200)" :key="i">
        <strong class="clip">{{ stem(file.name) }}-{{ one ? 'pages' : p.label }}.pdf</strong
        ><span class="muted num">{{ p.pages.length === 1 ? 'page' : 'pages' }} {{ pagesText(p.pages) }}</span>
      </li>
      <li v-if="parts.length > 200" class="muted">and {{ parts.length - 200 }} more</li>
    </ol>
    <template v-if="session && separators.length">
      <h3>Empty pages found</h3>
      <p class="hint">Untick a page that belongs to the document.</p>
      <ul class="empty scroll">
        <li v-for="e in separators" :key="e.page">
          <label
            ><TileSurface
              :session="session.session"
              :version="session.version"
              :page="e.page"
              :width="info[e.page]!.width"
              :height="info[e.page]!.height"
              :zoom="Math.min(70 / info[e.page]!.width, 90 / info[e.page]!.height)"
              :label="`Page ${e.page + 1}`"
            /><span
              ><input type="checkbox" :checked="!keep.includes(e.page)" @change="flip(e.page)" />{{ e.page + 1 }}</span
            ></label
          >
        </li>
      </ul>
    </template>
  </section>
</template>
<style scoped>
.thumbs {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 4px;
}
.thumbs button {
  display: grid;
  justify-items: center;
  align-items: center;
  gap: 4px;
  padding: 4px 0;
  border: 2px solid transparent;
  border-radius: var(--r);
}
.thumbs button[aria-pressed='true'] {
  border-color: var(--accent);
  background: var(--tint);
}
.plan > * {
  min-width: 0;
}

.plan {
  display: grid;
  gap: 8px;
  padding: 14px 16px;
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--panel);
  font-size: 13px;
}
ol {
  max-height: 170px;
  display: grid;
  gap: 2px;
}
ol li {
  display: flex;
  justify-content: space-between;
  gap: 14px;
}
.working {
  opacity: 0.5;
}
.empty {
  display: flex;
  gap: 12px;
  padding: 4px;
}
.empty label {
  display: grid;
  justify-items: center;
  gap: 6px;
}
.empty span {
  display: flex;
  gap: 5px;
  align-items: center;
}
</style>
