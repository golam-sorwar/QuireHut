<script setup lang="ts">
import { computed, inject } from 'vue';
import ContentsList from './ContentsList.vue';
import { blockStyle, display } from './layout';
import { roomKey, farKey } from './rooms';
import WordLine from './WordLine.vue';
import WordPicture from './WordPicture.vue';
import WordTable from './WordTable.vue';
import type { WordEditor } from './editor';
import type { Block, BlockLook, Look } from './review';
import { note } from './runs';

/** One paragraph, table, picture or list of contents, as it stands on the page. */
const props = defineProps<{
  editor: WordEditor;
  block: Block;
  index: number;
  active: boolean;
  disabled: boolean;
  /** The sign before a line of a list. */
  mark?: string | undefined;
  chosen: boolean;
  look: Look;
  blockLook?: BlockLook | undefined;
  normal?: Look | undefined;
  /** In points. */
  before: number;
  after: number;
  /** Why it can't be changed, for a paragraph that is only shown. */
  reason: string;
}>();
const emit = defineEmits<{ go: [i: number]; drop: []; caption: [] }>();
const { typeInto, replace, input, paste, span, choose, index: at, draft, blocks } = props.editor;
const object = computed(() => !!(props.block.table || props.block.picture || props.block.contents));
const room = inject(roomKey, () => undefined);
const own = computed(() => (object.value ? room(props.block) : undefined));
const isFar = inject(farKey, () => false);
const around = computed(() => {
  const far = object.value ? undefined : room(props.block);
  const sum = (points: number, more = 0) => (more ? `calc(${points}pt + ${more}px)` : points + 'pt');
  return {
    paddingTop: sum(props.before, far?.push),
    paddingBottom: sum(props.after, far?.tail),
    // By itself, it is not laid out again with every letter written elsewhere.
    display: isFar(props.block) ? 'flow-root' : undefined,
  };
});
const inner = computed(() => {
  // The room above and below is counted by itself, as it is left out where a page ends.
  const { marginTop: _above, marginBottom: _below, ...style } = blockStyle(props.block, props.look);
  return style;
});
const fallback = computed(() => !!props.block.heading && !props.look.sizePt && !props.block.format?.size);
function focused() {
  if (!draft.value.trim()) at.value = props.index;
}
function drawn(next: Block, typed?: { before: string; after: string; place: string }) {
  if (typed) typeInto(props.index, next, typed.before, typed.after, typed.place);
  else replace(props.index, next);
}
</script>
<template>
  <div
    data-block
    :class="[
      'block',
      { heading: block.heading, 'heading-fallback': fallback, proposed: block.before !== undefined, multiselected: chosen },
    ]"
    :style="around"
  >
    <slot />
    <div v-if="object" class="object" :style="own ? { height: own.height + 'px' } : undefined">
      <div data-thing :class="{ placed: own }" :style="own ? { top: own.push + 'px' } : undefined">
        <WordTable
          v-if="block.table"
          :name="'Table ' + (index + 1)"
          :grid="block.table"
          :locked="block.locked"
          :table-look="blockLook?.table"
          :normal="normal"
          :data-at="index"
          :disabled="disabled || !!draft.trim()"
          :active="active"
          :rooms="own?.rows"
          @select="focused"
          @change="drawn"
        />
        <WordPicture
          v-else-if="block.picture"
          :picture="block.picture"
          :data-at="index"
          :disabled="disabled"
          @focusin="focused"
          @change="(picture, typed) => drawn({ ...block, picture }, typed)"
          @caption="emit('caption')"
        />
        <ContentsList
          v-else
          :block="block"
          :blocks="blocks"
          :data-at="index"
          :disabled="disabled"
          :rooms="own?.rows"
          @select="focused"
          @change="drawn"
          @go="emit('go', $event)"
          @remove="emit('drop')"
        />
      </div>
    </div>
    <div v-else data-lines :style="inner">
      <div v-if="block.locked" tabindex="0" :data-at="index" class="locked" :title="reason" :style="display(block, look)">
        {{ block.text || (blockLook?.unseen ? reason : '') }}
      </div>
      <WordLine
        v-else
        :index="index"
        :block="block"
        :block-look="blockLook"
        :normal="normal"
        :active="active"
        :disabled="disabled"
        :mark="mark"
        @type="input"
        @range="
          (s) => {
            if (!span || span.start === span.end) span = s;
          }
        "
        @choose="choose(index, $event)"
        @paste="paste"
      />
      <small v-for="(r, j) of block.runs?.filter(note)" :key="j" class="footnote">
        {{ j + 1 }} · {{ r.endnote ? 'Endnote' : 'Footnote' }}: {{ note(r) }}
      </small>
    </div>
    <small v-if="block.locked && !object && !blockLook?.unseen" class="reason">{{ reason }}</small>
  </div>
</template>
<style scoped>
.block {
  position: relative;
}
.object {
  position: relative;
}
.object:focus-within {
  z-index: 3;
}
.placed {
  position: absolute;
  inset-inline: 0;
}
.multiselected {
  background: rgb(5 99 193 / 14%);
}
.heading-fallback {
  font-weight: 600;
  font-size: 16pt;
}
.block:first-of-type.heading-fallback {
  font-size: 20pt;
  letter-spacing: -0.3px;
}
.footnote {
  display: block;
  padding: 4px 2px;
  color: #4a5568;
  font-size: 9pt;
  font-weight: 400;
  border-top: 1px solid #d4dce3;
  overflow-wrap: anywhere;
}
.locked {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
.locked:hover,
.locked:focus {
  background: rgb(5 99 193 / 5%);
}
/* Beside the words, so that it takes no room on the page. */
.reason {
  position: absolute;
  top: 0;
  inset-inline-end: 0;
  padding: 2px 8px;
  font: 12px var(--font);
  color: #4a5568;
  background: #ffffff;
  border: 1px solid #d5dce3;
  border-radius: 8px;
  opacity: 0;
  pointer-events: none;
}
.block:hover .reason,
.locked:focus ~ .reason,
.block:focus-within .reason {
  opacity: 1;
}
.proposed .locked,
.proposed :deep(.para) {
  color: #116b48;
  text-decoration: underline;
  text-underline-offset: 0.25em;
}
</style>
