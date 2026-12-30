<script setup lang="ts">
import { onMounted, ref, shallowRef } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import { Lines } from '@/lib/markdown/text';
import ModalDialog from '@/components/ModalDialog.vue';
import { Fence } from '../code';
import { nameOf, notebook, type NoteList } from '../notebook';
import { front } from '../write/shapes';
import { linkedNote } from './follow';
import { byFile, plain, references, sources } from './references';
import { reference } from './wiki';

const props = defineProps<{ note: NoteFile }>();
const emit = defineEmits<{ close: []; jump: [id: string, revision: string, at: number] }>();
type Hit = { id: string; revision: string; title: string; heading: string; at: number; snippet: string; mention: boolean };
const hits = shallowRef<Hit[]>([]),
  busy = ref(true),
  error = ref(''),
  partial = ref(false);
onMounted(async () => {
  try {
    const list = await notebook<NoteList>({ act: 'list' });
    const id = props.note.id,
      name = nameOf(props.note),
      file = list.fileNames?.[id];
    const extra = list.notes.filter((n) => n.links.some((raw) => reference(raw)?.note === id)).map((n) => n.id);
    const found = await sources(name, extra);
    partial.value = found.partial || !!list.unread;
    const result: Hit[] = [];
    const same = list.notes.filter((n) => plain(nameOf(n)) === plain(name));
    const relative = file && byFile(list, file)?.id === id ? file : undefined;
    for (const source of found.notes) {
      if (source.id === id) continue;
      const lines = new Lines(source.text),
        fence = new Fence();
      let next = front(lines) + 1,
        heading = '',
        pos = -1;
      const aliases = new Set(
        source.links
          .map(reference)
          .filter((r) => r?.note === id)
          .map((r) => plain(r!.alias.split(/[|#]/)[0]!)),
      );
      for (const hit of references(lines, name)) {
        if (hit.kind === 'file' && hit.name !== relative) continue;
        if (hit.kind === 'wiki') {
          if (plain(hit.name) !== plain(name) && !aliases.has(plain(hit.name))) continue;
          if (linkedNote(hit.name, source, same)?.id !== id) continue;
        }
        const [line, col] = lines.place(hit.range.start);
        for (; next <= line; next++) {
          const text = lines.text[next]!;
          if (fence.code(text)) continue;
          const title = /^ {0,3}#{1,6}\s+(.+)/.exec(text)?.[1];
          if (title) {
            heading = title.slice(0, 120);
            pos = lines.start(next);
          }
        }
        const snippet = lines.text[line]!.slice(Math.max(0, col - 60), col + 100);
        result.push({
          id: source.id,
          revision: source.revision,
          title: nameOf(source),
          heading,
          at: pos < 0 ? hit.range.start : pos,
          snippet,
          mention: hit.kind === 'mention',
        });
        if (result.length === 200) {
          partial.value = true;
          break;
        }
      }
      if (result.length === 200) break;
    }
    hits.value = result;
  } catch {
    error.value = 'Couldn’t read the other notes. Close this window and try again.';
  } finally {
    busy.value = false;
  }
});
</script>
<template>
  <ModalDialog title="Backlinks and mentions" @close="emit('close')">
    <p v-if="busy" role="status">Looking through the notebook…</p>
    <p v-else-if="error" role="alert">{{ error }}</p>
    <p v-else-if="!hits.length">No links or mentions found.</p>
    <p v-if="partial" role="status">Only part of the notebook was checked.</p>
    <div class="scroll results">
      <section v-for="label of ['Backlinks', 'Unlinked mentions']" :key="label" :aria-label="label">
        <h3>{{ label }}</h3>
        <button
          type="button"
          class="btn quiet"
          v-for="(hit, i) of hits.filter((h) => h.mention === (label === 'Unlinked mentions'))"
          :key="i"
          @click="emit('jump', hit.id, hit.revision, hit.at)"
        >
          <strong>{{ hit.title }}{{ hit.heading ? ' · ' + hit.heading : '' }}</strong
          ><span>{{ hit.snippet }}</span>
        </button>
      </section>
    </div>
    <div class="actions"><button type="button" class="btn" @click="emit('close')">Close</button></div>
  </ModalDialog>
</template>
<style scoped>
.results {
  max-height: 55vh;
}
section:not(:has(button)) {
  display: none;
}
h3 {
  font-size: 14px;
  margin-block: 12px;
}
section button {
  display: grid;
  text-align: left;
  justify-content: start;
  white-space: normal;
  overflow-wrap: anywhere;
  height: auto;
  width: 100%;
}
</style>
