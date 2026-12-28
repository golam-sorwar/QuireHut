<script setup lang="ts">
import { computed, reactive, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import ColourMenu from '@/components/work/ColourMenu.vue';
import { settings } from '@/lib/store';
import PagePicture from './PagePicture.vue';
import { CUSTOM, fromTwips, keepStandard, margins, marginsOf, sizeOf, sizes, twips, wide, wrong, type Scope } from './paper';
import { watermarks } from './edges';
import type { Book, Paper } from './review';

const props = defineProps<{
  paper: Paper;
  book?: Book | undefined;
  watermark: string;
  /** How many sections there are, and the one the cursor is in, counted from one. */
  sections: number;
  section: number;
  /** Whether the cursor is behind the beginning of its section, so that a new one can start there. */
  divides: boolean;
}>();
const emit = defineEmits<{
  apply: [paper: Paper, book: Book, watermark: string, scope: Scope];
  close: [];
}>();
const plain = <T,>(value: T): T => JSON.parse(JSON.stringify(value)) as T;
const draft = reactive<Paper>(plain(props.paper)),
  book = reactive<Book>({ mirrored: false, evenPages: false, ...props.book }),
  mark = ref(props.watermark),
  scope = ref<Scope>('all'),
  standard = ref(false),
  ownSize = ref(false),
  ownMargins = ref(false),
  tab = ref<'page' | 'look'>('page');
const unit = computed(() => settings.units);
const step = computed(() => (unit.value === 'mm' ? 1 : unit.value === 'cm' ? 0.1 : 0.05));
type Length = 'width' | 'height' | 'top' | 'right' | 'bottom' | 'left' | 'binding' | 'head' | 'foot' | 'gap';
const shown = (key: Length) => (Number.isFinite(draft[key]) ? fromTwips(draft[key], unit.value) : '');
function put(key: Length, e: Event) {
  const n = (e.target as HTMLInputElement).valueAsNumber;
  // The number of the file stays exact when the same one is typed again.
  if (n !== shown(key)) draft[key] = Math.round(n * twips[unit.value]);
}
const size = computed({
  get: () => (ownSize.value ? CUSTOM : sizeOf(draft)),
  set: (name: string) => {
    ownSize.value = name === CUSTOM;
    const sides = sizes[name];
    if (!sides) return;
    const lies = wide(draft);
    [draft.width, draft.height] = lies ? [sides[1], sides[0]] : sides;
  },
});
function turn(lies: boolean) {
  if (wide(draft) !== lies) [draft.width, draft.height] = [draft.height, draft.width];
}
const preset = computed({
  get: () => (ownMargins.value ? CUSTOM : marginsOf(draft, book.mirrored)),
  set: (name: string) => {
    ownMargins.value = name === CUSTOM;
    const m = margins[name];
    if (!m) return;
    Object.assign(draft, { top: m.top, right: m.right, bottom: m.bottom, left: m.left });
    book.mirrored = !!m.mirrored;
  },
});
const around = computed<[Length, string][]>(() => [
  ['top', 'Top'],
  ['bottom', 'Bottom'],
  ['left', book.mirrored ? 'Inside' : 'Left'],
  ['right', book.mirrored ? 'Outside' : 'Right'],
]);
const more = [
  ['binding', 'Room for binding'],
  ['head', 'Header from the edge'],
  ['foot', 'Footer from the edge'],
] as const;
const problem = computed(() => wrong(draft));
const border = computed({
  get: () => draft.border?.style ?? '',
  set: (style: string) => {
    draft.border = style ? { width: 8, color: '1A1D24', ...draft.border, style } : undefined;
  },
});
const borders = [
  ['', 'None'],
  ['single', 'Line'],
  ['double', 'Double line'],
  ['dashed', 'Dashes'],
  ['dotted', 'Dots'],
];
const known = computed(() => borders.some(([id]) => id === border.value));
const papers = [
  ['White', '#ffffff'],
  ['Cream', '#fdf6e3'],
  ['Light grey', '#f1f3f5'],
  ['Light blue', '#eaf2fb'],
  ['Light green', '#ebf6ee'],
  ['Light pink', '#fbecef'],
] as const;
function apply() {
  if (problem.value) return;
  if (standard.value) keepStandard(draft);
  emit('apply', plain(draft), plain(book), mark.value.trim(), scope.value);
}
</script>
<template>
  <Teleport to="body">
    <ModalDialog wide title="Page setup" @close="emit('close')">
      <form class="setup" data-studio="document" novalidate @submit.prevent="apply">
        <div class="tabs" role="tablist" aria-label="Page setup">
          <button
            v-for="[id, label] in [
              ['page', 'Paper and margins'],
              ['look', 'Look and columns'],
            ] as const"
            :key="id"
            type="button"
            role="tab"
            :aria-selected="tab === id"
            :class="['btn', { primary: tab === id }]"
            @click="tab = id"
          >
            {{ label }}
          </button>
        </div>
        <div v-show="tab === 'page'" class="stack fields scroll">
          <label class="stack"
            >Paper size
            <select v-model="size" class="select">
              <option v-for="(_, name) in sizes" :key="name" :value="name">{{ name }}</option>
              <option :value="CUSTOM">Custom</option>
            </select>
          </label>
          <div v-if="size === CUSTOM" class="pair">
            <label
              v-for="[key, label] in [
                ['width', 'Width'],
                ['height', 'Height'],
              ] as const"
              :key="key"
              class="stack"
              >{{ label }} ({{ unit }})
              <input class="input" type="number" :step="step" min="0" :value="shown(key)" @input="put(key, $event)" />
            </label>
          </div>
          <div class="pair" role="radiogroup" aria-label="Direction">
            <button
              v-for="[lies, label] in [
                [false, 'Upright'],
                [true, 'Wide'],
              ] as const"
              :key="label"
              type="button"
              role="radio"
              class="btn way"
              :aria-checked="wide(draft) === lies"
              @click="turn(lies)"
            >
              <span class="sheet" :class="{ lies }" />{{ label }}
            </button>
          </div>
          <label class="stack"
            >Margins
            <select v-model="preset" class="select">
              <option v-for="(_, name) in margins" :key="name">{{ name }}</option>
              <option :value="CUSTOM">Custom</option>
            </select>
          </label>
          <div class="four">
            <label v-for="[key, label] in around" :key="key" class="stack"
              >{{ label }} ({{ unit }})
              <input class="input" type="number" :step="step" :value="shown(key)" @input="put(key, $event)" />
            </label>
          </div>
          <details>
            <summary>Header, footer and binding</summary>
            <div class="stack inner">
              <div class="pair">
                <label v-for="[key, label] in more" :key="key" class="stack"
                  >{{ label }} ({{ unit }})
                  <input class="input" type="number" min="0" :step="step" :value="shown(key)" @input="put(key, $event)" />
                </label>
              </div>
              <label class="row"
                ><input v-model="book.mirrored" type="checkbox" /> Mirror the margins of left and right pages</label
              >
            </div>
          </details>
        </div>
        <div v-show="tab === 'look'" class="stack fields scroll">
          <div class="pair">
            <label class="stack"
              >Columns
              <select v-model.number="draft.columns" class="select">
                <option v-for="n in Math.max(3, props.paper.columns)" :key="n" :value="n">{{ n }}</option>
              </select>
            </label>
            <label v-if="draft.columns > 1" class="stack"
              >Room between ({{ unit }})
              <input class="input" type="number" min="0" :step="step" :value="shown('gap')" @input="put('gap', $event)" />
            </label>
          </div>
          <label v-if="draft.columns > 1" class="row"
            ><input v-model="draft.divided" type="checkbox" /> Line between the columns</label
          >
          <label class="stack"
            >Text on the page
            <select v-model="draft.vertical" class="select">
              <option :value="undefined">At the top</option>
              <option value="center">In the middle</option>
              <option value="bottom">At the bottom</option>
              <option v-if="draft.vertical === 'both'" value="both">Spread out</option>
            </select>
          </label>
          <label class="stack"
            >Watermark
            <input v-model="mark" class="input" maxlength="60" list="page-watermarks" placeholder="None" />
            <datalist id="page-watermarks"><option v-for="w in watermarks" :key="w" :value="w" /></datalist>
          </label>
          <div class="pair">
            <label class="stack"
              >Page border
              <select v-model="border" class="select">
                <option v-for="[id, label] in borders" :key="id" :value="id">{{ label }}</option>
                <option v-if="!known" :value="border">As in the file</option>
              </select>
            </label>
            <label v-if="draft.border" class="stack"
              >Thickness
              <select v-model.number="draft.border.width" class="select">
                <option v-for="n in new Set([4, 8, 12, 24, 48, draft.border.width])" :key="n" :value="n">{{ n / 8 }} pt</option>
              </select>
            </label>
          </div>
          <div class="row colours">
            <span>Page colour</span>
            <ColourMenu
              label="Page colour"
              icon="fill-colour"
              none="No colour"
              :only="papers"
              :value="'#' + (book.color ?? 'ffffff')"
              @pick="book.color = $event ? $event.slice(1).toUpperCase() : undefined"
            />
            <template v-if="draft.border">
              <span>Border colour</span>
              <ColourMenu
                label="Border colour"
                icon="borders"
                none="Black"
                :value="'#' + draft.border.color"
                @pick="draft.border!.color = $event ? $event.slice(1).toUpperCase() : '1A1D24'"
              />
            </template>
          </div>
          <label v-if="sections > 1 && section > 1" class="stack"
            >This section begins
            <select v-model="draft.start" class="select">
              <option :value="undefined">On a new page</option>
              <option value="continuous">On the same page</option>
              <option value="evenPage">On the next even page</option>
              <option value="oddPage">On the next odd page</option>
              <option v-if="draft.start === 'nextColumn'" value="nextColumn">In the next column</option>
            </select>
          </label>
        </div>
        <div class="picture"><PagePicture :paper="draft" :book="book" :watermark="mark.trim()" /></div>
        <div class="foot">
          <p v-if="problem" role="alert">{{ problem }}</p>
          <div class="row">
            <label class="row"
              >Use for
              <select v-model="scope" class="select" aria-label="Use for">
                <option value="all">the whole document</option>
                <option v-if="sections > 1" value="section">section {{ section }} of {{ sections }}</option>
                <option v-if="divides" value="here">everything from the cursor on</option>
                <option v-else-if="sections > 1" value="here">section {{ section }} and all after it</option>
              </select>
            </label>
            <label class="row" title="Paper, margins and columns for every new document"
              ><input v-model="standard" type="checkbox" /> Use as standard</label
            >
            <span class="grow" />
            <button type="button" class="btn" @click="emit('close')">Cancel</button>
            <button type="submit" class="btn primary" :disabled="!!problem"><AppIcon name="check" :size="16" />Apply</button>
          </div>
        </div>
      </form>
    </ModalDialog>
  </Teleport>
</template>
<style scoped>
.setup {
  display: grid;
  grid-template: auto minmax(0, 1fr) auto / minmax(260px, 380px) minmax(0, 1fr);
  gap: 12px 24px;
  flex: 1;
  min-height: 0;
}
.tabs,
.foot {
  grid-column: 1 / -1;
}
.tabs {
  display: flex;
  gap: 8px;
}
.fields {
  grid-column: 1;
  grid-row: 2;
  align-content: start;
  padding: 2px 8px 2px 2px;
}
.picture {
  grid-column: 2;
  grid-row: 2;
  display: flex;
  align-items: center;
  justify-content: center;
  min-height: 220px;
  padding: 16px;
  overflow: hidden;
  background: var(--stage);
  border-radius: var(--r-s);
}
.picture svg {
  width: 100%;
  height: 100%;
  max-width: 520px;
  max-height: 480px;
}
.pair,
.four {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}
.way {
  justify-content: center;
}
.way[aria-checked='true'] {
  border-color: var(--accent);
  box-shadow: inset 0 0 0 1px var(--accent);
}
.sheet {
  width: 13px;
  height: 18px;
  border: 1.5px solid currentcolor;
  border-radius: 2px;
}
.sheet.lies {
  width: 18px;
  height: 13px;
}
summary {
  cursor: pointer;
}
.inner {
  margin-top: 8px;
}
.colours {
  flex-wrap: wrap;
}
.foot > .row {
  flex-wrap: wrap;
}
.foot .select {
  width: auto;
}
.foot p {
  margin-bottom: 8px;
}
@media (max-width: 700px) {
  .setup {
    grid-template: auto auto minmax(180px, 1fr) auto / minmax(0, 1fr);
    overflow-y: auto;
  }
  .picture {
    grid-column: 1;
    grid-row: 3;
  }
}
</style>
