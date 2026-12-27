<script setup lang="ts">
import { reviewAccess } from '@/lib/system-care/review';
import { computed, inject, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { CareExtraReview } from '@/bindings/CareExtraReview';
import type { CareExtraSource } from '@/bindings/CareExtraSource';
import AppIcon from '@/components/AppIcon.vue';
import { useCarePlan } from '@/lib/system-care/sharedPlan';
import ExtraProject from './ExtraProject.vue';
import { call } from '@/lib/bridge';
import { bytes, plural } from '@/lib/format';
import type { SystemCareContext, SystemCareRequest } from '@/lib/system-care/contract';

const props = defineProps<{ context: SystemCareContext }>();
const emit = defineEmits<{ request: [request: SystemCareRequest] }>();

const project = ref(false);
const plan = useCarePlan();
const editorCaches = computed(
  () =>
    plan?.groups.value.filter(
      (group) => group.kind === 'cleanup' && ['Cursor · compiled scripts', 'Windsurf · compiled scripts'].includes(group.name),
    ) ?? [],
);
const result = shallowRef<CareExtraReview>();
const message = ref('');
const busy = ref(false);
let reading = '';
const enabled = computed(() => props.context.visible && !props.context.busy && !busy.value);
const sources = computed(() => result.value?.sources ?? []);
const matched = computed(() => sources.value.filter((row) => row.bytes !== null));
const largest = computed(() => Math.max(1, ...matched.value.map((row) => row.bytes ?? 0)));
const skipped = computed(() => sources.value.filter((row) => row.status !== 'Missing' && row.status !== 'Checked'));
const empty = computed(() =>
  sources.value.filter((row) => row.status === 'Missing' || (row.status === 'Checked' && row.bytes === null)),
);
const folder = computed(() => props.context.folder && props.context.snapshot?.folder);
const conventional = new Map([
  ['__pycache__', 'Compiled Python modules'],
  ['node_modules', 'JavaScript packages'],
  ['vendor', 'Possible installed packages'],
  ['target', 'Possible Rust or Java builds'],
  ['build', 'Possible build results'],
  ['dist', 'Possible release files'],
  ['.gradle', 'Gradle project data'],
  ['.venv', 'Python environment'],
  ['bin', 'Possible programs or releases'],
  ['obj', 'Possible build files'],
]);
const projectRows = computed(() => folder.value?.rows.filter((row) => row.directory && conventional.has(row.name)) ?? []);
const details = {
  studio: {
    icon: 'layers',
    label: 'Local model files',
    note: 'Use LM Studio to manage these models. Moving an imported model could remove your only copy.',
  },
  hub: {
    icon: 'layers',
    label: 'Model downloads',
    note: 'Model versions may share files. Check the revisions in Hugging Face before removing any.',
  },
  logs: {
    icon: 'lock',
    label: 'Server logs',
    note: 'Logs can contain sensitive requests. Keep them private and manage them in Ollama.',
  },
  gradle: {
    icon: 'code',
    label: 'Wrapper downloads and libraries',
    note: 'Projects may still run this version. Let Gradle manage its own distributions.',
  },
  nuget: {
    icon: 'code',
    label: 'Package download cache',
    note: 'NuGet shares this cache between builds. Review HTTP downloads in NuGet after closing your builds.',
  },
  aiEditor: {
    icon: 'code',
    label: 'Editor page cache',
    note: 'Manage page data in your editor. Only old compiled scripts can enter a cleanup review. Chats, prompts and drafts stay.',
  },
  reports: {
    icon: 'lock',
    label: 'Diagnostic files',
    note: 'Logs and crash reports may contain personal details. Review them in the app before sharing.',
  },
  browser: {
    icon: 'apps',
    label: 'Recognised cache records',
    note: 'Close private tabs and use the browser’s own controls. Sign-ins and site data are outside this estimate.',
  },
  build: {
    icon: 'code',
    label: 'Developer workspace',
    note: 'This folder can hold active projects. Review it in your development tools.',
  },
  cache: {
    icon: 'apps',
    label: 'Possible app cache',
    note: 'Use the app’s cache controls. Removing app data could lose offline files or sign you out.',
  },
} as const;
function explain(name: string) {
  if (name.endsWith('page cache')) return details.browser;
  if (name === 'App logs and crash reports') return details.reports;
  if (name === 'Xcode build folders' || name === 'Visual Studio cache') return details.build;
  switch (name) {
    case 'Cursor':
    case 'Windsurf':
      return details.aiEditor;
    case 'LM Studio':
      return details.studio;
    case 'Hugging Face':
      return details.hub;
    case 'Ollama':
      return details.logs;
    case 'Gradle':
      return details.gradle;
    case 'NuGet':
      return details.nuget;
    default:
      return details.cache;
  }
}
const permissions = inject(reviewAccess, null);
function coverage(row: CareExtraSource) {
  switch (row.status) {
    case 'Missing':
      return 'Standard folder absent';
    case 'Checked':
      return 'No matching files';
    case 'Partial':
      return 'Only part checked';
    case 'Permission needed':
      return 'Protected app data is off';
    case 'Not allowed':
      return 'Access is blocked';
    case 'Unverified':
      return 'Unrecognised layout';
    default:
      return 'Could not read this folder';
  }
}
function clear() {
  const previous = reading;
  reading = '';
  busy.value = false;
  message.value = '';
  result.value = undefined;
  if (previous) void call('cancelSystemCare', { id: previous }).catch(() => {});
}
function stop() {
  clear();
  message.value = 'Check stopped. Nothing changed.';
}
async function check() {
  if (!enabled.value || project.value) return;
  clear();
  reading = crypto.randomUUID();
  const id = reading;
  busy.value = true;
  try {
    const next = await call('careExtraSources', { id });
    if (reading === id) result.value = next;
  } catch {
    if (reading === id) message.value = 'Could not check these locations. Try again when the drive is available.';
  } finally {
    if (reading === id) {
      reading = '';
      busy.value = false;
    }
  }
}

watch([() => props.context.visible, () => props.context.tabId, () => props.context.revision, project], clear, { flush: 'sync' });
onBeforeUnmount(clear);
</script>

<template>
  <div class="extra" data-testid="sc-extra-sources">
    <div class="care-actions" role="group" aria-label="What to review">
      <button type="button" class="btn quiet" :aria-pressed="!project" @click="project = false">
        <AppIcon name="layers" :size="17" />Apps and models
      </button>
      <button type="button" class="btn quiet" data-testid="sc-one-project" :aria-pressed="project" @click="project = true">
        <AppIcon name="code" :size="17" />One project
      </button>
    </div>
    <section v-if="project" class="care-card">
      <div class="care-actions">
        <AppIcon name="folder" :size="21" />
        <h3 class="grow">{{ context.folder?.name ?? 'Review a local project' }}</h3>
        <button
          type="button"
          class="btn"
          :class="{ primary: !folder }"
          :disabled="!enabled"
          data-testid="sc-project-pick"
          @click="emit('request', { type: 'choose-folder' })"
        >
          <AppIcon name="folder" :size="17" />{{ context.folder ? 'Change project' : 'Choose project' }}
        </button>
      </div>
      <p class="hint">Folder sizes include protected files. Check separately for parts you can rebuild.</p>
      <p v-if="context.busy" role="status">Checking your project…</p>
      <template v-else-if="folder">
        <p v-if="!context.recursive" class="hint">Turn on Include subfolders above to measure their sizes.</p>
        <p v-if="folder.truncated || folder.skipped || folder.omitted || folder.scanLimited" class="hint">
          Only the displayed top-level entries are compared. Other folders may be missing.
        </p>
        <ul v-if="projectRows.length" class="care-list" aria-label="Possible project folders">
          <li v-for="(row, i) in projectRows" :key="i">
            <AppIcon name="lock" :size="17" /><bdi>{{ row.name }}</bdi>
            <span class="grow hint">{{ conventional.get(row.name) }}</span>
            <span class="num">{{
              context.recursive && !row.skipped && !folder.truncated && !folder.scanLimited
                ? bytes(row.logical)
                : 'Size not known'
            }}</span>
          </li>
        </ul>
        <p v-else role="status" class="hint">No familiar build folders in the entries shown.</p>
        <ExtraProject v-if="plan" :context="context" />
        <div class="care-actions">
          <button
            type="button"
            class="btn quiet"
            data-testid="sc-project-map"
            :disabled="!enabled"
            @click="emit('request', { type: 'navigate', section: 'storage', task: 'large' })"
          >
            <AppIcon name="layers" :size="17" />Open Space Map
          </button>
        </div>
      </template>
      <div class="care-note">
        <AppIcon name="shield" :size="17" /> Keep source code, releases and unsaved work. Only choose generated files you know you
        can rebuild.
      </div>
    </section>
    <template v-else>
      <section class="care-card">
        <div class="care-actions">
          <AppIcon name="layers" :size="21" />
          <h3 class="grow">What takes up space?</h3>
          <button v-if="busy" type="button" class="btn" data-testid="sc-extra-stop" @click="stop">Cancel</button>
          <button v-else type="button" class="btn primary" :disabled="!enabled" data-testid="sc-extra-check" @click="check">
            <AppIcon :name="result ? 'retry' : 'scan'" :size="17" />{{ result ? 'Check again' : 'Check local sizes' }}
          </button>
        </div>
        <p class="hint">
          Check local models, app and browser caches, logs and build folders. Model names may appear. This check reads no file
          contents.
        </p>
        <p v-if="busy || message" role="status">{{ busy ? 'Checking file sizes…' : message }}</p>
        <template v-if="result">
          <div class="care-actions hint" role="status">
            <AppIcon name="shield" :size="17" /> Managed elsewhere · No files selected
            <span v-if="skipped.length" class="badge warn">Not fully checked</span>
          </div>
          <div v-if="matched.length" class="sources">
            <details v-for="row in matched" :key="row.name" class="source">
              <summary>
                <span class="line">
                  <AppIcon :name="explain(row.name).icon" :size="19" />
                  <bdi>{{ row.name }}</bdi>
                  <span class="num"
                    >{{ row.bytes === null ? 'Size not known' : bytes(row.bytes)
                    }}{{ row.status === 'Partial' ? ' · Partial' : '' }}</span
                  >
                  <AppIcon name="chevron" :size="16" />
                </span>
                <span class="track" aria-hidden="true"
                  ><span :style="{ width: ((row.bytes ?? 0) / largest) * 100 + '%' }"></span
                ></span>
              </summary>
              <p class="hint">{{ explain(row.name).label }} · {{ plural(row.files, 'file') }}</p>
              <ul v-if="row.models.length" class="care-list">
                <li v-for="model in row.models" :key="model.name">
                  <bdi class="grow">{{ model.name }}</bdi>
                  <span class="hint">{{
                    model.modified == null ? 'Date unknown' : 'Changed ' + new Date(model.modified).toLocaleDateString()
                  }}</span>
                  <span class="num">{{ bytes(model.bytes) }}</span>
                </li>
              </ul>
              <p>{{ explain(row.name).note }}</p>
            </details>
          </div>
          <p v-else role="status">
            {{
              skipped.length ? 'No sizes available for the locations checked.' : 'No matching files in the standard locations.'
            }}
          </p>
          <details v-if="skipped.length || empty.length">
            <summary>What was missed?</summary>
            <button
              type="button"
              class="btn quiet"
              v-if="permissions && skipped.some((s) => s.status === 'Permission needed' || s.status === 'Not allowed')"
              @click="permissions()"
            >
              Review permissions
            </button>
            <ul class="care-list">
              <li v-for="row in [...skipped, ...empty]" :key="row.name">
                <span class="grow">{{ row.name }}</span><span class="hint">{{ coverage(row) }}</span>
              </li>
            </ul>
          </details>
          <p class="hint">
            Sizes cover recognised files only. Shared files and custom locations can change these amounts. Nothing moves to
            Recovery here.
          </p>
        </template>
      </section>
      <section v-if="editorCaches.length" class="care-card" data-testid="sc-ai-editors">
        <div class="care-actions">
          <AppIcon name="code" :size="21" />
          <h3 class="grow">AI workspace</h3>
          <button type="button" class="btn" :disabled="!enabled" @click="plan?.review()">Review editor caches</button>
        </div>
        <ul class="care-list">
          <li v-for="group in editorCaches" :key="group.key">
            <AppIcon name="code" :size="17" />
            <span class="grow">{{ group.name }}</span><span class="num">{{ bytes(group.bytes) }}</span>
          </li>
        </ul>
        <p class="hint">
          Only compiled scripts at least 30 days old. Your editor rebuilds them. Chats, drafts and settings stay.
        </p>
      </section>
      <details class="care-card">
        <summary><AppIcon name="lock" :size="17" /> What stays protected?</summary>
        <p>
          Conversations, prompts, sign-ins, settings and offline messages stay with their apps. Check mail attachments in your
          mail app.
        </p>
        <p>
          For older package downloads, use Check caches. Keep offline downloads protected if you need to build without a
          connection.
        </p>
      </details>
    </template>
  </div>
</template>
<style scoped>
.extra,
.sources,
.source[open] {
  display: grid;
  gap: 12px;
  min-width: 0;
}
.extra {
  grid-template-columns: minmax(0, 1fr);
}
.extra button[aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
.source {
  border-top: 1px solid var(--line);
  padding-block: 10px;
}
.source summary {
  display: grid;
  gap: 8px;
  list-style: none;
  cursor: pointer;
}
.source summary::-webkit-details-marker {
  display: none;
}
.line {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto auto;
  gap: 10px;
  align-items: center;
}
.source[open] .line svg:last-child {
  transform: rotate(90deg);
}
.track {
  display: block;
  background: var(--line);
  border-radius: 8px;
  height: 5px;
  overflow: hidden;
}
.track span {
  display: block;
  background: var(--action);
  height: 100%;
  border-radius: 8px;
}
.extra .care-note svg,
.extra summary svg {
  vertical-align: middle;
}
@media (forced-colors: active) {
  .extra button[aria-pressed='true'] {
    outline: 2px solid Highlight;
  }
  .track span {
    background: Highlight;
    forced-color-adjust: none;
  }
}
</style>
