<script setup lang="ts">
import { computed, nextTick, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { asError, call, draw } from '@/lib/bridge';
import { defaultImportOptions, invokeDataCommand, type DataTable } from '@/lib/data';
import { bytes, explain, note } from '@/lib/format';
import { dropJob, finished, settings } from '@/lib/store';
import ModalDialog from './ModalDialog.vue';

const props = defineProps<{ files: OpenedFile[] }>();
const list = useTemplateRef<HTMLElement>('list');
const canvas = useTemplateRef<HTMLCanvasElement>('canvas');
const index = ref(0);
const showing = ref(false);
const selected = ref(0);
const file = computed(() => (showing.value ? props.files[index.value] : undefined));
const start = computed(() => Math.floor(selected.value / 100) * 100);
const visible = computed(() => props.files.slice(start.value, start.value + 100));
const problem = ref('');
const message = ref('');
const text = ref<string | null>(null);
const table = shallowRef<{ headers: string[]; rows: string[][] } | null>(null);
const painted = ref(false);

watch(
  () => props.files,
  () => {
    showing.value = false;
    selected.value = index.value = 0;
  },
);

function focusRow() {
  selected.value = index.value;
  void nextTick(() => list.value?.querySelector<HTMLElement>('[tabindex="0"]')?.focus());
}
function step(by: number) {
  index.value = Math.max(0, Math.min(props.files.length - 1, index.value + by));
  if (!showing.value) focusRow();
}
function open(at: number) {
  index.value = at;
  showing.value = true;
}
function close() {
  showing.value = false;
  focusRow();
}
function arrows(e: KeyboardEvent) {
  const by = e.key === 'ArrowDown' || e.key === 'ArrowRight' ? 1 : e.key === 'ArrowUp' || e.key === 'ArrowLeft' ? -1 : 0;
  if (!by || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
  e.preventDefault();
  e.stopPropagation();
  step(by);
}

watch([file, canvas], async ([f, c], _, cleanup) => {
  message.value = '';
  problem.value = '';
  text.value = null;
  table.value = null;
  painted.value = false;
  if (!f || !c) return;
  let stale = false;
  let job = '';
  cleanup(() => {
    stale = true;
    c.width = c.height = 0;
    if (job) void call('cancel', { job }).catch(() => undefined);
  });

  // Word needs the same private conversion as Documents to PDF. Keep only the rendered page.
  async function firstPage(doc: OpenedFile) {
    job = await call('start', {
      request: {
        schema: 1,
        inputs: [{ handle: doc.handle, revision: doc.revision }],
        steps: [{ op: 'office-to-pdf' }],
        pattern: '{stem}.pdf',
        resource: settings.resource,
      },
    });
    let own = '';
    try {
      if (stale) return;
      const item = (await finished(job)).items[0];
      if (stale) return;
      if (item?.error) throw item.error;
      const result = item?.outputs[0];
      if (!result) {
        problem.value = 'No preview was made. Try opening the file again.';
        return;
      }
      own = (await call('useOutput', { handle: result.handle })).handle;
      if (stale) return;
      message.value = ['First page', ...result.facts.warnings.map(note)].join(' · ');
      return await draw('thumb', { handle: own, max: 1024 });
    } finally {
      if (own) await call('forget', { handles: [own] }).catch(() => undefined);
      await dropJob(job);
      job = '';
    }
  }

  try {
    if (f.error) throw f.error;
    if (/\.(csv|tsv|xlsx|xlsm)$/i.test(f.name)) {
      const data = await invokeDataCommand<DataTable>('dataLoad', { handle: f.handle, options: defaultImportOptions() });
      if (stale) return;
      table.value = { headers: data.headers.slice(0, 12), rows: data.rows.slice(0, 25).map((row) => row.cells.slice(0, 12)) };
      message.value = [
        data.sheetName,
        data.rows.length > 25 && 'First 25 rows',
        data.headers.length > 12 && 'First 12 columns',
        ...data.warnings.map(note),
      ]
        .filter(Boolean)
        .join(' · ');
      return;
    }
    if (/\.(txt|md|markdown|mdown|json|jsonl|yaml|yml|toml|xml|html?|css|js|ts|vue|rs|py|log|ini|sql)$/i.test(f.name)) {
      const result = (await call('runTool', { kind: 'devtools.open', handles: [f.handle], params: { encoding: 'auto' } })) as {
        text: string;
      };
      if (stale) return;
      text.value = result.text.slice(0, 8000);
      if (result.text.length > 8000) message.value = 'Showing the start of this file.';
      return;
    }
    const office = /\.(docx|odt|rtf|pptx|odp)$/i.test(f.name);
    const pdf = f.info?.type === 'pdf' || /\.pdf$/i.test(f.name);
    if (
      !office &&
      !pdf &&
      f.info?.type !== 'image' &&
      !/\.(jpe?g|jfif|png|webp|avif|gif|bmp|tiff?|ico|heic|heif|svg|psd)$/i.test(f.name)
    ) {
      message.value = 'Quick look has no preview for this file type.';
      return;
    }
    const p = office ? await firstPage(f) : await draw('thumb', { handle: f.handle, max: 1024 });
    if (stale || !p) return;
    if (pdf) message.value = 'First page';
    c.width = p.width;
    c.height = p.height;
    const context = c.getContext('2d');
    if (!context) {
      problem.value = 'This preview could not be displayed.';
      return;
    }
    context.putImageData(new ImageData(p.data, p.width, p.height), 0, 0);
    painted.value = true;
  } catch (e) {
    if (stale) return;
    const err = asError(e);
    const { title, next } = explain(err);
    problem.value =
      err.code === 'passwordRequired' ? 'This file is protected. Open it to enter the password.' : title + '. ' + next;
  }
});
</script>

<template>
  <div class="stack">
    <div class="row">
      <span class="hint">Press Space for Quick look. Use the arrow keys to move between files.</span>
      <template v-if="files.length > 100">
        <button type="button" class="btn" :disabled="!start" @click="step(-100)">Previous group</button>
        <span class="num">{{ start + 1 }}–{{ start + visible.length }}</span>
        <button type="button" class="btn" :disabled="start + 100 >= files.length" @click="step(100)">Next group</button>
      </template>
    </div>
    <div ref="list" v-memo="[files, selected]" class="choices scroll" @keydown="arrows">
      <button
        v-for="(item, i) in visible"
        :key="item.handle"
        type="button"
        class="btn quiet"
        :aria-label="'Quick look ' + item.name"
        aria-haspopup="dialog"
        :tabindex="selected === start + i ? 0 : -1"
        @keydown.space.prevent="open(start + i)"
        @click="open(start + i)"
      >
        <span class="clip grow">{{ item.name }}</span>
        <span class="num muted">{{ bytes(item.bytes) }}</span>
        <span>Quick look</span>
      </button>
    </div>
  </div>

  <ModalDialog v-if="file" wide title="Quick look" @close="close" @keydown="arrows">
    <strong class="clip" aria-live="polite">{{ file.name }}</strong>
    <div class="preview scroll" tabindex="0" aria-label="File preview">
      <canvas ref="canvas" v-show="painted" role="img" :aria-label="'Preview of ' + file.name" />
      <p v-if="problem" role="alert">{{ problem }}</p>
      <pre v-else-if="text !== null" class="selectable">{{ text || 'This file is empty.' }}</pre>
      <table v-else-if="table">
        <thead>
          <tr>
            <th v-for="(heading, n) in table.headers" :key="n" scope="col">{{ heading }}</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="(row, i) in table.rows" :key="i">
            <td v-for="(cell, n) in row" :key="n">{{ cell }}</td>
          </tr>
        </tbody>
      </table>
      <p v-else-if="!painted && !message" role="status">Preparing preview…</p>
    </div>
    <p v-if="message" class="muted warnings scroll">{{ message }}</p>
    <div class="actions">
      <button type="button" class="btn" :disabled="index === 0" @click="step(-1)">Previous</button>
      <span class="num">{{ index + 1 }} of {{ files.length }}</span>
      <button type="button" class="btn" :disabled="index + 1 >= files.length" @click="step(1)">Next</button>
      <button type="button" class="btn primary" autofocus @click="close">Close</button>
    </div>
  </ModalDialog>
</template>

<style scoped>
.row,
.actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.choices {
  max-height: 150px;
  border: 1px solid var(--line);
  border-radius: var(--r);
}
.choices button {
  width: 100%;
  text-align: left;
  justify-content: flex-start;
}
.choices button[tabindex='0'] {
  background: var(--tint);
  color: var(--tint-ink);
}
.preview {
  flex: 1;
  min-height: 0;
  padding: 12px;
  background: var(--stage);
  border-radius: var(--r);
}
canvas {
  display: block;
  margin: auto;
  max-width: 100%;
  max-height: 100%;
}
pre,
.warnings {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
.warnings {
  max-height: 70px;
}
table {
  border-collapse: collapse;
  background: var(--panel);
}
td,
th {
  padding: 6px 10px;
  border: 1px solid var(--line);
  white-space: pre;
  text-align: left;
}
</style>
