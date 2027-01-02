<script setup lang="ts">
/** One open tab. Hidden tabs keep their state; closing a tab releases everything it held. */
import { computed, defineAsyncComponent, provide, useTemplateRef } from 'vue';
import { modals, tabVisible } from '@/lib/shortcuts';
import { commandTool, understand } from '@/lib/commands';
import { changePdfTask, activeId, capabilities, reviewedTables, settings, type Tab } from '@/lib/store';
import { toolById } from '@/lib/tools';
const PdfStudio = defineAsyncComponent(() => import('./PdfStudio.vue'));
const PdfConvert = defineAsyncComponent(() => import('./PdfConvert.vue'));
const BatchView = defineAsyncComponent(() => import('./BatchView.vue')),
  PrepareView = defineAsyncComponent(() => import('./PrepareView.vue')),
  CheckDocs = defineAsyncComponent(() => import('./CheckDocs.vue')),
  CompareDocs = defineAsyncComponent(() => import('./CompareDocs.vue')),
  CompressView = defineAsyncComponent(() => import('./CompressView.vue'));
const TablesView = defineAsyncComponent(() => import('./TablesView.vue')),
  ScanView = defineAsyncComponent(() => import('./ScanView.vue')),
  TransferView = defineAsyncComponent(() => import('./TransferView.vue'));
const CleanView = defineAsyncComponent(() => import('./CleanView.vue')),
  DataMerge = defineAsyncComponent(() => import('./DataMerge.vue')),
  FormBuilder = defineAsyncComponent(() => import('./FormBuilder.vue')),
  RedactMany = defineAsyncComponent(() => import('./RedactMany.vue'));
const CaptureView = defineAsyncComponent(() => import('./CaptureView.vue'));
const FilmView = defineAsyncComponent(() => import('./FilmView.vue'));
const SpreadsheetStudio = defineAsyncComponent(() => import('./SpreadsheetStudio.vue'));
const FilesView = defineAsyncComponent(() => import('./FilesView.vue'));
const SystemCareView = defineAsyncComponent(() => import('./SystemCareView.vue'));
const DevToolsView = defineAsyncComponent(() => import('./DevToolsView.vue'));
const MarkdownStudio = defineAsyncComponent(() => import('./MarkdownStudio.vue'));
const DocumentStudio = defineAsyncComponent(() => import('./DocumentStudio.vue'));
const NotesView = defineAsyncComponent(() => import('./NotesView.vue'));
const ReviewText = defineAsyncComponent(() => import('./ReviewText.vue'));
const ImageStudio = defineAsyncComponent(() => import('./ImageStudio.vue')),
  PdfEditor = defineAsyncComponent(() => import('./PdfEditor.vue')),
  ToolView = defineAsyncComponent(() => import('./ToolView.vue'));
const props = defineProps<{ tab: Tab; pane?: string }>();
const emit = defineEmits<{ activate: [] }>();
const active = computed(() => props.tab.id === activeId.value);
provide(tabVisible, active);
const heading = useTemplateRef<HTMLButtonElement>('heading');
function activate(event: Event) {
  if (!props.pane || active.value) return;
  // A recovery dialog can finish opening in the second pane. Keep its tab in front until it closes.
  if (modals.open && !(event.target instanceof Element && event.target.closest('[role="dialog"]'))) return;
  emit('activate');
  // A click on blank space must not leave the caret in the editor that no longer owns commands.
  if (event.type !== 'focusin') heading.value?.focus({ preventScroll: true });
}
const asked = props.tab.kind === 'tool' && props.tab.tool === 'command' ? props.tab.values : undefined;
const command = asked
  ? understand(String(asked.text), capabilities.value?.ocrLanguages ?? [], settings.ocrLanguages).commands[Number(asked.option)]
  : undefined;
const devIds = new Set(['structured', 'codegen', 'text', 'utilities', 'logs-env', 'http-jwt', 'design', 'codes', 'email', 'api']);
function devTool(
  tab: Tab,
): 'structured' | 'codegen' | 'text' | 'utilities' | 'logs-env' | 'http-jwt' | 'design' | 'codes' | 'email' | 'api' | undefined {
  const id = tab.kind === 'tool' ? String(tab.values?.utility ?? '') : '';
  return devIds.has(id)
    ? (id as 'structured' | 'codegen' | 'text' | 'utilities' | 'logs-env' | 'http-jwt' | 'design' | 'codes' | 'email' | 'api')
    : undefined;
}
const panel = computed(() => {
  const t = props.tab.kind === 'document' && props.tab.task && toolById(props.tab.task.tool);
  return t && t.view === 'form' ? t : undefined;
});
const form = computed(() => {
  if (command) return commandTool(command);
  const t = props.tab.kind === 'tool' ? toolById(props.tab.tool) : undefined;
  return t?.view === 'form' ? t : undefined;
});
</script>
<template>
  <div
    class="host"
    :class="{ pane: !!pane, 'pane-active': pane && active }"
    :role="pane ? 'region' : undefined"
    :aria-label="pane"
    :tabindex="pane ? -1 : undefined"
    @pointerdown.capture="activate"
    @focusin.capture="activate"
    @contextmenu.capture="activate"
    @click.capture="activate"
  >
    <button v-if="pane" ref="heading" class="pane-title" type="button" :aria-pressed="active" :title="pane">
      <span class="clip">{{ pane }}</span><strong v-if="active">Active</strong>
    </button>
    <BatchView v-if="tab.kind === 'batch'" />
    <template v-else-if="tab.kind === 'document'"
      ><PdfEditor v-if="tab.session.info.type === 'pdf'" :tab="tab" :task="!!tab.task" @close-task="changePdfTask(tab.id)">
        <template #task>
          <template v-if="tab.task">
            <ToolView
              v-if="panel"
              :key="tab.task.serial"
              :id="tab.id"
              :tool="panel"
              :files="tab.task.files"
              :values="tab.task.values"
              :dock="tab.task"
            />
            <PdfConvert v-else :key="tab.task.serial" :files="tab.task.files" dock />
          </template>
        </template> </PdfEditor
      ><ImageStudio v-else :tab="tab"
    /></template>
    <template v-else-if="tab.kind === 'tool'"
      ><PdfStudio v-if="tab.tool === 'pdf-studio'" />
      <PdfConvert
        v-else-if="tab.tool === 'convert-pdf' || tab.tool === 'create-pdf'"
        :files="tab.files"
        :create="tab.tool === 'create-pdf'" />
      <CompressView v-else-if="tab.tool === 'compress-image'" :files="tab.files" /><CompareDocs
        v-else-if="tab.tool === 'compare'"
        :files="tab.files" /><PrepareView
        v-else-if="tab.tool === 'prepare-upload'"
        :id="tab.id"
        :files="tab.files"
        :preset="String(tab.values?.preset ?? '')" /><CheckDocs
        v-else-if="tab.tool === 'check'"
        :section="String(tab.values?.section ?? '')"
        :files="tab.files" /><CleanView v-else-if="tab.tool === 'sanitise'" :id="tab.id" :files="tab.files" /><RedactMany
        v-else-if="tab.tool === 'find-redact'"
        :id="tab.id"
        :files="tab.files" /><FormBuilder v-else-if="tab.tool === 'build-form'" :id="tab.id" :files="tab.files" /><DataMerge
        v-else-if="tab.tool === 'fill-copies'"
        :id="tab.id"
        :files="tab.files" /><ReviewText v-else-if="tab.tool === 'review-ocr'" :id="tab.id" :files="tab.files" /><TablesView
        v-else-if="tab.tool === 'tables'"
        :id="tab.id"
        :files="tab.files" /><ScanView v-else-if="tab.tool === 'scan'" :id="tab.id" /><MarkdownStudio
        v-else-if="tab.tool === 'markdown-studio'"
        :id="tab.id"
        :files="tab.files" /><DocumentStudio
        v-else-if="tab.tool === 'document-studio'"
        :id="tab.id"
        :files="tab.files" /><NotesView
        v-else-if="tab.tool === 'notes'"
        :id="tab.id"
        :quick="tab.values?.action === 'quick'"
        :new-note="tab.values?.action === 'new'"
        :note-id="String(tab.values?.noteId ?? '')"
        :route-serial="Number(tab.values?.routeSerial ?? 0)" /><SpreadsheetStudio
        v-else-if="tab.tool === 'data-studio'"
        :id="tab.id"
        :files="tab.files"
        :as-sheet="tab.values?.asSheet === true"
        :compare="tab.values?.compare === true"
        :initial-left="reviewedTables.get(tab.id) ?? null" /><CaptureView
        v-else-if="tab.tool === 'capture'"
        :id="tab.id"
        :files="tab.files" /><FilmView v-else-if="tab.tool === 'film'" :id="tab.id" :files="tab.files" /><FilesView
        v-else-if="tab.tool === 'files'"
        :id="tab.id"
        :route-serial="Number(tab.values?.routeSerial ?? 0)"
        :section="String(tab.values?.section ?? '')"
        :incoming="tab.files" /><SystemCareView
        v-else-if="tab.tool === 'system-care'"
        :id="tab.id"
        :route-serial="Number(tab.values?.routeSerial ?? 0)"
        :section="String(tab.values?.section ?? '')" /><DevToolsView
        v-else-if="tab.tool === 'developer-tools'"
        :id="tab.id"
        :route-serial="Number(tab.values?.routeSerial ?? 0)"
        :studio-mode="String(tab.values?.studio ?? '')"
        :initial-tool="devTool(tab) ?? 'structured'" /><TransferView
        v-else-if="tab.tool === 'copy-files'"
        :id="tab.id" /><ToolView v-else-if="form" :id="tab.id" :tool="form" :files="tab.files" :values="tab.values ?? {}"
    /></template>
  </div>
</template>
<style scoped>
.host {
  height: 100%;
}
.pane {
  position: relative;
  min-width: 0;
  padding-top: var(--bar);
  background: var(--canvas);
}
.pane-title {
  position: absolute;
  inset: 0 0 auto;
  display: flex;
  align-items: center;
  gap: 8px;
  height: var(--bar);
  padding-inline: var(--gap-3);
  color: var(--muted);
  background: var(--sunken);
  font-size: var(--text);
}
.pane-active .pane-title {
  color: var(--tint-ink);
  background: var(--tint);
  box-shadow: inset 0 -2px var(--focus);
}
.pane-title:focus-visible {
  outline-offset: -2px;
}
.pane-title strong {
  margin-left: auto;
}
</style>
