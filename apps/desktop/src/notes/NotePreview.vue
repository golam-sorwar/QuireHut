<script setup lang="ts">
import { onMounted, ref, useTemplateRef } from 'vue';
import NoticeLine from '@/components/work/NoticeLine.vue';
import { type Desk, keyOf } from '@/lib/markdown/desk';
import { build, places, type Shows } from '@/lib/markdown/preview';
import { tick } from '@/lib/markdown/lists';
import '@/markdown/reading.css';
import { picture } from './pictures';

const props = defineProps<{ desk: Desk }>();
const body = useTemplateRef<HTMLElement>('body');
const error = ref(false);
const more = ref(false);
const shows: Shows = {
  picture,
  formula(box, text) {
    box.textContent = text;
  },
  drawing() {},
  contents() {},
  note(label) {
    return label;
  },
};
let from = 0;
async function show() {
  error.value = false;
  more.value = false;
  const d = props.desk;
  try {
    await d.flush();
    const count = Math.min(80, d.parts.length - from);
    if (!count) return;
    await d.look(from, count);
    if (!body.value) return;
    const batch = document.createDocumentFragment();
    for (const part of d.parts.slice(from, from + count)) {
      const piece = d.pieces.get(keyOf(part));
      if (!piece) throw new Error();
      const node = build(piece, shows);
      // A tick changes one character, so the remaining offsets are stable.
      for (const row of node.querySelectorAll('li.task')) {
        const check = row.querySelector<HTMLInputElement>(':scope > input');
        const offset = places.get(row)?.[0];
        if (!check || offset === undefined) continue;
        const at = part[3] + offset;
        check.disabled = false;
        check.setAttribute('aria-label', row.textContent?.trim() || 'Checklist item');
        check.onchange = () => {
          const change = tick(d.lines, at, at);
          if (!change || !d.edit(change)) check.checked = !check.checked;
        };
      }
      // Plain URLs remain text. Never follow a link out of a notebook.
      for (const a of node.querySelectorAll('a')) a.replaceWith(...a.childNodes);
      batch.append(node);
    }
    body.value.append(batch);
    from += count;
    more.value = from < d.parts.length;
  } catch {
    error.value = true;
  }
}
onMounted(show);
</script>
<template>
  <div class="live scroll" aria-label="Note preview" tabindex="0">
    <div ref="body" />
    <p v-if="!desk.lines.length" class="muted">Write something to see it here.</p>
    <NoticeLine
      v-if="error"
      tone="failed"
      message="The preview could not open. You can still edit the note."
      :action="{ label: 'Try again', run: show }"
    />
    <button v-if="more" class="btn" @click="show">Show more</button>
  </div>
</template>
<style scoped>
.live {
  flex: 1;
  min-height: 0;
  padding: 24px;
  font-size: 14px;
  line-height: 1.6;
}
.live :deep(img) {
  max-width: 100%;
  height: auto;
}
</style>
