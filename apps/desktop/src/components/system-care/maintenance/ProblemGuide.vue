<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import BackupStatus from './BackupStatus.vue';
import AppIcon from '@/components/AppIcon.vue';
import { call } from '@/lib/bridge';
import { bytes } from '@/lib/format';
import type { SystemCareContext, SystemCareRequest } from '@/lib/system-care/contract';

const props = defineProps<{ context: SystemCareContext; expired: boolean }>();
const emit = defineEmits<{ request: [request: SystemCareRequest]; space: [] }>();
const problems = [
  { id: 'search', label: 'Search cannot find a file', icon: 'search' },
  { id: 'website', label: 'A website opens the wrong page', icon: 'shield' },
  { id: 'space', label: 'It says there is no space', icon: 'layers' },
  { id: 'save', label: 'An app cannot save', icon: 'save' },
  { id: 'slow', label: 'My computer is slow', icon: 'desktop' },
  { id: 'backups', label: 'Backups use too much space', icon: 'history' },
] as const;
type Issue = (typeof problems)[number]['id'];
const problem = ref<Issue>('search');
const website = ref<'one' | 'all'>();
const pending = ref(false);
const saved = ref<'found' | 'missing'>();
const current = computed(() => (props.expired || props.context.error ? null : props.context.snapshot));
const platform = computed(() => props.context.snapshot?.platform);
const selection = computed(() => problems.find((p) => p.id === problem.value));
const disabled = computed(() => !props.context.visible || props.context.busy);
const observation = computed(() => {
  const reading = current.value;
  if (problem.value === 'backups') return '';
  if (!reading) return 'No current reading. You can still follow the checks below.';
  if (problem.value === 'search')
    return reading.unsavedCount || reading.draftCount
      ? 'There’s unfinished work. Check it before looking for a saved copy.'
      : 'No unfinished work was reported in this window. Other apps may still have unsaved files.';
  if (problem.value === 'website') return 'Browser history and site contents stay private.';
  if (problem.value === 'slow')
    return reading.activeCount
      ? 'There’s work in progress. This alone cannot explain a slowdown.'
      : 'No unfinished jobs were reported. The cause is still unknown.';
  return '';
});
const search = computed(() => {
  if (platform.value === 'macos') return 'Review Spotlight search categories and excluded folders in System Settings.';
  if (platform.value === 'windows') return 'Review search indexing and excluded folders in Windows settings.';
  return 'Check the search locations and excluded folders in your desktop settings.';
});
const backup = computed(() => {
  if (platform.value === 'macos') return 'Check the last successful Time Machine backup and available space on its destination.';
  if (platform.value === 'windows') return 'Review the backup location and retention rules in File History or your backup app.';
  return 'Review the destination and retention rules in your backup or snapshot tool.';
});
let version = 0;
function reset() {
  version++;
  website.value = undefined;
  saved.value = undefined;
  pending.value = false;
}
watch([problem, () => props.context.visible, () => props.context.tabId, () => props.context.revision], reset, { flush: 'sync' });
onBeforeUnmount(reset);

async function checkSaved() {
  if (disabled.value || pending.value) return;
  const id = ++version;
  pending.value = true;
  saved.value = undefined;
  try {
    const files = await call('pickFiles', { many: false, kinds: [] });
    const handles = files.map((f) => f.handle).filter(Boolean);
    const found = files.length === 1 && !!files[0]?.handle && !files[0]?.error;
    if (handles.length) await call('forget', { handles });
    if (id === version && files.length) saved.value = found ? 'found' : 'missing';
  } catch {
    if (id === version) saved.value = 'missing';
  } finally {
    if (id === version) pending.value = false;
  }
}
</script>
<template>
  <div class="help">
    <div class="choices" role="group" aria-label="What happened?">
      <button
        v-for="choice in problems"
        :key="choice.id"
        type="button"
        class="btn quiet"
        :aria-pressed="problem === choice.id"
        :data-testid="'sc-help-' + choice.id"
        @click="problem = choice.id"
      >
        <AppIcon :name="choice.icon" :size="18" />{{ choice.label }}
      </button>
    </div>
    <section class="care-card">
      <h3>{{ selection?.label }}</h3>
      <p v-if="observation" class="care-note" role="status">{{ observation }}</p>
      <template v-if="problem === 'search'">
        <p>Open the folder where you saved it. If the file is there, choose it to confirm that QuireHut can see a saved copy.</p>
        <div class="care-actions">
          <button
            type="button"
            class="btn primary"
            :disabled="disabled || pending"
            data-testid="sc-check-saved"
            @click="checkSaved"
          >
            <AppIcon name="folder" :size="16" />Check a saved file
          </button>
        </div>
        <p class="hint" v-if="current?.unsavedCount">QuireHut has unsaved files. Save your changes first.</p>
        <p v-if="saved" class="care-note" role="status">
          {{
            saved === 'found'
              ? 'Found a saved file. Check whether it contains your latest changes. ' + search
              : 'Could not confirm a saved copy. Check recent files and unfinished work in the original app.'
          }}
        </p>
        <p v-else class="hint">If it is missing, check recent files and unfinished work in the original app first.</p>
      </template>
      <template v-else-if="problem === 'website'">
        <div class="care-actions">
          <button
            v-for="key in ['one', 'all'] as const"
            :key="key"
            class="btn"
            type="button"
            :aria-pressed="website === key"
            @click="website = key"
          >
            {{ key === 'one' ? 'One site' : 'Many sites' }}
          </button>
        </div>
        <template v-if="website === 'one'">
          <p>Check the address and bookmark first. Save unfinished forms before reviewing this site’s data.</p>
          <div class="care-actions">
            <button
              type="button"
              class="btn primary"
              :disabled="disabled"
              @click="emit('request', { type: 'navigate', section: 'privacy', task: 'site' })"
            >
              Review a site reset
            </button>
          </div>
        </template>
        <p v-else-if="website === 'all'">
          Check the startup page, search engine and extensions in this browser profile. Leave managed settings with your
          administrator.
        </p>
        <p v-else class="hint">Does this happen on just one site or across the browser?</p>
      </template>
      <template v-else-if="problem === 'space'">
        <p>
          {{
            current && !current.scratchMissing && current.scratchFree !== null
              ? bytes(current.scratchFree) + ' free for temporary work.'
              : 'Temporary space not checked.'
          }}
          The final file may use another drive.
        </p>
        <div class="care-actions">
          <button type="button" class="btn primary" :disabled="disabled" @click="emit('space')">Check job space</button>
          <button
            type="button"
            class="btn"
            :disabled="disabled"
            @click="emit('request', { type: 'navigate', section: 'cleanup', task: 'recovery' })"
          >
            Review Recovery
          </button>
        </div>
      </template>
      <template v-else-if="problem === 'save'">
        <p v-if="current?.folder">
          {{ current.folder.free === null ? 'Space unknown.' : bytes(current.folder.free) + ' available.' }} QuireHut could read
          this folder. The other app may have different access.
        </p>
        <p v-else>
          {{
            context.folder
              ? 'This folder could not be checked. Reconnect its drive and choose it again.'
              : 'Choose the save folder to check access and available space.'
          }}
        </p>
        <div class="care-actions">
          <button type="button" class="btn primary" :disabled="disabled" @click="emit('request', { type: 'choose-folder' })">
            {{ context.folder ? 'Choose folder again' : 'Choose save folder' }}
          </button>
        </div>
        <p class="hint">Write access is untested. Keep the document open and try Save As with a new name in a local folder.</p>
      </template>
      <template v-else-if="problem === 'slow'">
        <p>Start a short check during your usual work. Mark the moment it slows down, then compare the readings.</p>
        <div class="care-actions">
          <button
            class="btn primary"
            type="button"
            :disabled="disabled"
            @click="emit('request', { type: 'navigate', section: 'performance', task: 'activity' })"
          >
            Check a slowdown
          </button>
        </div>
      </template>
      <template v-else>
        <BackupStatus v-if="context.visible" :key="context.tabId + ':' + context.revision" :busy="context.busy" automatic />
        <p>{{ backup }}</p>
        <p class="care-note">
          Keep backup sets intact. Test restoring a file before changing retention in the app that manages them.
        </p>
        <p class="hint">
          Shared data can count towards several backups. The size of one backup does not tell you how much space you could get
          back.
        </p>
      </template>
    </section>
  </div>
</template>

<style scoped>
.help {
  display: grid;
  grid-template-columns: minmax(210px, 32%) minmax(0, 1fr);
  gap: 16px;
  align-items: start;
}
.choices {
  display: grid;
  gap: 4px;
}
.choices button {
  display: flex;
  justify-content: flex-start;
  text-align: left;
  min-height: 44px;
}
.choices svg {
  flex-shrink: 0;
}
.btn[aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
@container (max-width:620px) {
  .help {
    grid-template-columns: minmax(0, 1fr);
  }
  .choices {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
</style>
