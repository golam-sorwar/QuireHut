<script setup lang="ts">
import { computed, inject } from 'vue';
import { pageKey } from './rooms';
import type { Block } from './review';

/** The list as it will be in the file. It follows the headings while they are written. */
const props = defineProps<{
  block: Block;
  blocks: Block[];
  disabled: boolean;
  /** Room before lines that begin on a new page, in pixels. The title is line zero. */
  rooms?: Record<number, number> | undefined;
}>();
const emit = defineEmits<{ change: [block: Block]; go: [index: number]; remove: []; select: [] }>();
const pageOf = inject(pageKey, () => undefined);
const list = computed(() => props.block.contents!);
const lines = computed(() =>
  props.blocks
    .map((b, i) => ({ b, i }))
    .filter(({ b }) => b.heading && b.heading <= list.value.levels && !b.hidden && b.text.trim())
    .map(({ b, i }) => ({ i, level: b.heading!, text: b.text.replace(/\s+/gu, ' ').trim() })),
);
const change = (part: Partial<NonNullable<Block['contents']>>) =>
  emit('change', { ...props.block, contents: { ...list.value, ...part } });
</script>
<template>
  <nav class="contents" tabindex="-1" aria-label="Contents list" @focusin="emit('select')">
    <strong data-row>{{ list.title }}</strong>
    <button
      v-for="(line, n) of lines"
      data-row
      :key="line.i"
      type="button"
      :style="{ paddingInlineStart: (line.level - 1) * 11 + 'pt', marginTop: rooms?.[n + 1] ? rooms[n + 1] + 'px' : undefined }"
      @click="emit('go', line.i)"
    >
      <span>{{ line.text }}</span><i aria-hidden="true"></i><b v-if="pageOf(line.i)">{{ pageOf(line.i) }}</b>
    </button>
    <p v-if="!lines.length">Headings will be listed here.</p>
    <div class="tools">
      <label
        >Levels
        <select
          :value="list.levels"
          :disabled="disabled"
          aria-label="Heading levels in the list"
          @change="change({ levels: Number(($event.target as HTMLSelectElement).value) })"
        >
          <option v-for="n in 6" :key="n" :value="n">{{ n }}</option>
        </select></label
      >
      <button type="button" class="btn quiet" :disabled="disabled" @click="emit('remove')">Remove list</button>
    </div>
  </nav>
</template>
<style scoped>
.contents {
  position: relative;
  display: grid;
  border-radius: 8px;
}
.contents:hover,
.contents:focus-within {
  background: rgb(5 99 193 / 5%);
}
strong {
  font-size: 16pt;
}
.contents > button {
  display: flex;
  align-items: baseline;
  gap: 4px;
  padding-block: 0 3pt;
  color: inherit;
  background: none;
  border: 0;
  font: inherit;
  text-align: start;
}
b {
  font-weight: inherit;
}
i {
  flex: 1;
  border-bottom: 1px dotted #8a94a3;
}
p {
  margin: 0;
  color: #5c6675;
}
/* The tools of the list are there only while it is being used. */
.tools {
  position: absolute;
  top: 4px;
  right: 4px;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 4px 4px 4px 12px;
  color: var(--ink);
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 12px;
  font: 13px var(--font);
  opacity: 0;
}
.contents:hover .tools,
.contents:focus-within .tools {
  opacity: 1;
}
.tools select {
  height: 28px;
  color: inherit;
  background: none;
  border: 1px solid var(--line);
  border-radius: 8px;
}
</style>
