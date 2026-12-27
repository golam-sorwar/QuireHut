<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import CareIcon from '../CareIcon.vue';
import AppIcon from '@/components/AppIcon.vue';
import { compareReviews, inspectCopy, type Review, type SelectionHint } from '@/lib/system-care/privacy/sharing';
import { plural } from '@/lib/format';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { active, dropped, openTool } from '@/lib/store';
import type { SystemCareContext } from '@/lib/system-care/contract';
const props = defineProps<{ context: SystemCareContext; selection?: SelectionHint }>();
const emit = defineEmits<{ reset: [] }>();
const first = shallowRef<Review | null>(null);
const latest = shallowRef<Review | null>(null);
const pending = ref(false);
const error = ref('');
let request = 0;
const report = computed(() => latest.value ?? first.value);
const rows = computed(() => (first.value && latest.value ? compareReviews(first.value, latest.value) : null));
function clear() {
  request++;
  pending.value = false;
  error.value = '';
  first.value = latest.value = null;
  emit('reset');
}
watch([() => props.context.visible, () => props.context.tabId, () => props.context.revision, () => props.selection], clear, {
  flush: 'sync',
});
onBeforeUnmount(() => {
  request++;
});

// Drops follow the same inspect-and-release path as the picker. A drop can never open the copy tool.
function receive(files: OpenedFile[]) {
  if (pending.value || props.context.busy || !props.context.visible) {
    void inspectCopy(() => false, undefined, files).catch(() => {
      error.value = 'Couldn’t release that selection.';
    });
    return;
  }
  void choose(false, files);
}
watch(
  () => props.context.visible,
  (visible) => {
    if (visible) dropped.value = receive;
    else if (dropped.value === receive) dropped.value = null;
  },
  { immediate: true, flush: 'sync' },
);
onBeforeUnmount(() => {
  if (dropped.value === receive) dropped.value = null;
});

async function choose(prepare = false, files?: OpenedFile[]) {
  if (pending.value || props.context.busy || !props.context.visible) return;
  error.value = '';
  pending.value = true;
  const id = ++request;
  const current = () => id === request && props.context.visible;
  try {
    const next = await inspectCopy(
      current,
      prepare
        ? (file, checked) => {
            const tool = checked.kind === 'PDF' ? 'sanitise' : 'image-privacy';
            openTool(tool, [file]);
            const opened = active.value;
            const handed =
              opened.kind === 'tool' && opened.tool === tool && opened.files.some((item) => item.handle === file.handle);
            if (!handed) error.value = 'The copy tool could not open. Finish the current task and try again.';
            return handed;
          }
        : undefined,
      files,
      prepare || !first.value ? props.selection : undefined,
    );
    if (prepare) return;
    if (!current() || !next) return;
    emit('reset');
    if (!first.value) first.value = next;
    else if (first.value.kind !== next.kind) {
      latest.value = null;
      error.value = 'Choose the same file type to compare with the first check.';
    } else latest.value = next;
  } catch {
    if (current()) {
      latest.value = null;
      emit('reset');
      error.value = props.selection
        ? 'Couldn’t check that file. Choose the same name, size and type or check the folder again.'
        : 'Couldn’t check that copy. Choose an unlocked local PDF or photo.';
    }
  } finally {
    if (current()) pending.value = false;
  }
}
</script>

<template>
  <section class="care-card" data-testid="sc-share-inspect">
    <div class="care-actions">
      <CareIcon class="object" :name="report?.kind === 'Photo' ? 'photo' : 'privacy'" />
      <div class="grow">
        <h3>{{ latest ? 'Compare two copies' : first ? first.kind + ' check' : 'Find hidden details' }}</h3>
        <p class="hint">
          {{
            first
              ? 'Checks clear when you leave this screen.'
              : selection
                ? 'Choose or drop the file again to check hidden details. Only name, size and type can be compared.'
                : 'Drop one local PDF or photo here, or choose a file. The original stays unchanged.'
          }}
        </p>
      </div>
      <button
        type="button"
        class="btn primary"
        :disabled="pending || context.busy || !context.visible"
        data-testid="sc-share-pick"
        @click="choose()"
      >
        <AppIcon :name="first ? 'compare' : 'open'" :size="16" />{{
          pending ? 'Checking…' : first ? 'Compare another copy' : 'Check a file'
        }}
      </button>
      <button
        type="button"
        class="btn"
        :disabled="pending || context.busy || !context.visible"
        data-testid="sc-share-prepare"
        @click="choose(true)"
      >
        <AppIcon name="shield" :size="16" />Prepare a clean copy…
      </button>
      <button v-if="first || pending" type="button" class="btn quiet" @click="clear">
        <AppIcon name="close" :size="16" />{{ pending ? 'Dismiss' : 'Clear checks' }}
      </button>
    </div>
    <p class="hint">
      To prepare a copy, choose the source{{ first ? ' again' : '' }}. Review what to remove in the next tool, then save a new
      file. A changed PDF loses its signatures.
    </p>
    <p v-if="error" role="alert" class="care-note">{{ error }}{{ first ? ' Showing the first check.' : '' }}</p>
    <template v-if="report">
      <p class="summary" role="status">
        {{ latest ? 'Second copy' : 'First copy' }} ·
        {{
          report.signals.length
            ? plural(report.signals.length, 'type of detail', 'types of details') + ' found'
            : 'No supported details found'
        }}
      </p>
      <p v-if="first?.signed || latest?.signed" class="care-note">
        Keep the signed original. Changing a PDF can invalidate its signatures.
      </p>
      <template v-if="rows">
        <table v-if="rows.length">
          <thead>
            <tr>
              <th>Detail</th>
              <th>First</th>
              <th>Second</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="row in rows" :key="row.title">
              <th scope="row">{{ row.title }}</th>
              <td>{{ row.before }}</td>
              <td>{{ row.after }}</td>
            </tr>
          </tbody>
        </table>
        <p class="hint">Only reported counts are compared. The copies may have different contents.</p>
      </template>
      <div v-else-if="report.signals.length" class="signals">
        <details v-for="signal in report.signals" :key="signal.title">
          <summary>{{ signal.title }} · {{ signal.count }}</summary>
          <p class="hint">{{ signal.hint }}</p>
        </details>
      </div>
      <p v-if="report.signals.length" class="hint">
        {{
          report.kind === 'PDF' ? 'Review these items in Clean before sharing.' : 'Use Remove photo details to make a new copy.'
        }}
        Compare the final export here.
      </p>
    </template>
    <p class="hint">Only selected hidden details and metadata are checked. Always review visible content yourself.</p>
  </section>
</template>

<style scoped>
.object {
  width: 58px;
  height: 58px;
}
.summary {
  font: 500 17px/1.35 var(--display);
}
.signals {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(204px, 100%), 1fr));
  gap: 8px;
  align-items: start;
}
details {
  padding: 10px 12px;
  background: var(--sunken);
  border-radius: var(--r);
}
summary {
  cursor: pointer;
  font-size: 14px;
  color: var(--action);
}
details p {
  margin-top: 5px;
}
table {
  width: 100%;
  border-collapse: collapse;
  font-variant-numeric: tabular-nums;
}
th,
td {
  border-bottom: 1px solid var(--line);
  padding: 7px;
  text-align: right;
  font-size: 14px;
}
th {
  font-weight: 500;
}
tr :first-child {
  text-align: left;
}
</style>
