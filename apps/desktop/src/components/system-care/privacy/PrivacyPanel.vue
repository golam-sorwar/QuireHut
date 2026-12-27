<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import CareHero from '../CareHero.vue';
import CareTasks from '../CareTasks.vue';
import AppIcon from '@/components/AppIcon.vue';
import CacheReview from '@/components/system-care/cleanup/CacheReview.vue';
import HistoryReview from './HistoryReview.vue';
import RetentionReview from './RetentionReview.vue';
import { bytes } from '@/lib/format';
import type { SystemCareContext, SystemCareRequest } from '@/lib/system-care/contract';
import AccessReview from './AccessReview.vue';
import ShareInspection from './ShareInspection.vue';
import { protection, retentionSummary, sharingChecks, sharingRisks } from '@/lib/system-care/privacy/model';
import SensitiveNames from './SensitiveNames.vue';
import SiteReview from './SiteReview.vue';

const props = defineProps<{ context: SystemCareContext }>();
const emit = defineEmits<{ request: [request: SystemCareRequest] }>();

const task = ref('');
const tasks = [
  { id: 'sharing', title: 'Check before sharing', hint: 'Inspect a PDF or photo and prepare a clean copy.', icon: 'checklist' },
  { id: 'recent', title: 'Clear the recent list', hint: 'Remove entries and keep your files.', icon: 'history' },
  { id: 'cache', title: 'Clean browser cache', hint: 'Preview older cached files.', icon: 'layers' },
  {
    id: 'site',
    title: 'Review a site reset',
    hint: 'Check what a reset might affect.',
    icon: 'shield',
    testId: 'sc-privacy-site',
  },
  { id: 'permissions', title: 'Permissions', hint: 'See what Computer Care can check and change access.', icon: 'lock' },
  {
    id: 'sensitive',
    title: 'Find private documents',
    hint: 'Review file names or choose a PDF to check its text.',
    icon: 'lock',
  },
  { id: 'records', title: 'Review local records', hint: 'See what QuireHut keeps on this device.', icon: 'doc' },
] as const;
const showCounts = ref(false);
const sharing = ref<keyof typeof sharingRisks>('document');
const checked = ref<number[]>([]);
watch(task, () => {
  checked.value = [];
});
watch(sharing, () => {
  checked.value = [];
});
watch([() => props.context.visible, () => props.context.tabId], () => {
  checked.value = [];
  sharing.value = 'document';
  task.value = '';
  showCounts.value = false;
});
const summary = computed(() => (props.context.snapshot ? retentionSummary(props.context.snapshot) : null));
const counts = computed(
  () =>
    [
      { icon: 'doc', label: 'Unsaved files', count: summary.value?.unsavedCount },
      { icon: 'history', label: 'Recovery records', count: summary.value?.recoveryCount },
      { icon: 'image', label: 'Capture folders', count: summary.value?.captureCount },
      { icon: 'mail', label: 'Auto-start projects', count: summary.value?.mailAutoStart },
    ] as const,
);

const empty = computed(() => counts.value.every((row) => row.count === 0));

function setting(value?: boolean) {
  return value == null ? 'Not checked' : value ? 'On' : 'Off';
}
</script>

<template>
  <div class="care-panel" data-testid="sc-privacy-panel">
    <CareHero
      v-if="!task"
      kind="privacy"
      title="What are you sharing?"
      subtitle="Check a PDF or photo for hidden details before it leaves your device."
      :value="setting(summary?.keepRecents)"
      caption="Recent files"
    >
      <button type="button" class="btn primary" data-testid="sc-before-share" @click="task = 'sharing'">
        <AppIcon name="shield" :size="17" /> Check before sharing
      </button>
      <button type="button" class="btn" data-testid="sc-privacy-review" @click="task = 'records'">
        <AppIcon name="history" :size="17" />Review local records
      </button>
    </CareHero>
    <CareTasks :guided-task="context.guidedTask" v-model="task" section="Privacy" :items="tasks" />
    <SensitiveNames v-if="task === 'sensitive'" :context="context" />
    <SiteReview v-if="task === 'site'" :key="context.revision" />
    <details v-if="task === 'records'" class="care-card">
      <summary>Mail attachments · Managed by your mail app</summary>
      <p>
        Look for large messages or downloaded attachments in your mail app. Save a separate copy of anything you need before using
        its storage controls.
      </p>
      <p class="hint">
        Removing a message can remove it from other devices. QuireHut never opens your mailbox or deletes attachments here.
      </p>
    </details>
    <HistoryReview v-if="task === 'recent'" :context="context" />
    <CacheReview v-if="task === 'cache'" :context="context" browser @request="emit('request', $event)" />
    <ShareInspection
      :key="sharing"
      v-if="task === 'sharing' && (sharing === 'document' || sharing === 'image')"
      :context="context"
      @reset="checked = []"
    />
    <section v-if="task === 'sharing'" class="care-card">
      <div class="care-actions">
        <select
          v-model="sharing"
          class="select"
          aria-label="What you plan to share"
          data-testid="sc-privacy-sharing"
          autocomplete="off"
        >
          <option v-for="(risk, key) in sharingRisks" :key="key" :value="key">{{ risk.title }}</option>
        </select>
        <p class="grow" role="status">{{ sharingRisks[sharing].guidance }}</p>
      </div>
      <p class="hint">Review these points yourself before sending.</p>
      <label v-for="(step, index) in sharingChecks" :key="step" class="check">
        <input v-model="checked" type="checkbox" :value="index" /> {{ step }}
      </label>
      <div class="care-actions">
        <span role="status" class="grow"
          >{{ checked.length }} of {{ sharingChecks.length }} reviewed by you. QuireHut has not verified the contents.</span
        >
        <button type="button" class="btn" :disabled="!checked.length" @click="checked = []">
          <AppIcon name="retry" :size="16" /> Reset checks
        </button>
      </div>
    </section>
    <AccessReview
      v-if="task === 'permissions'"
      :platform="context.snapshot?.platform"
      :busy="context.busy"
      @choose="emit('request', { type: 'choose-folder' })"
    />
    <template v-if="task === 'records'">
      <p v-if="!summary" class="muted">
        {{ context.busy ? 'Checking local settings…' : 'Refresh to check local settings and counts.' }}
      </p>
      <RetentionReview :context="context" @request="emit('request', $event)">
        <button v-if="empty" type="button" class="btn quiet status" :aria-expanded="showCounts" @click="showCounts = !showCounts">
          <AppIcon name="layers" :size="17" />Record counts
          <span class="badge">All zero</span>
          <AppIcon name="chevron" :size="16" />
        </button>
        <div v-show="summary && (!empty || showCounts)" class="metrics">
          <div v-for="row in counts" :key="row.label" class="metric">
            <span class="symbol"><AppIcon :name="row.icon" :size="19" /></span>
            <strong class="num">{{ row.count?.toLocaleString() ?? 'Not checked' }}</strong>
            <span class="hint">{{ row.label }}</span>
          </div>
        </div>
        <div class="settings">
          <span
            ><AppIcon name="folder" :size="16" /> Temporary space
            <strong class="num">{{
              summary?.temporaryBytes == null ? 'Not checked' : bytes(summary.temporaryBytes)
            }}</strong></span
          >
          <span
            ><AppIcon name="history" :size="16" /> Recent files
            <strong class="badge" :class="{ good: summary?.keepRecents }">{{ setting(summary?.keepRecents) }}</strong></span
          >
          <span
            ><AppIcon name="save" :size="16" /> Keep unfinished work
            <strong class="badge" :class="{ good: summary?.keepUnsaved }">{{ setting(summary?.keepUnsaved) }}</strong></span
          >
        </div>
      </RetentionReview>
      <details class="care-card">
        <summary><AppIcon name="lock" :size="19" />Protection</summary>
        <p v-if="!summary?.keepRecents" class="hint">Existing entries · Not checked</p>
        <p>
          In Settings → Privacy, turning off recent files stops new entries and tries to clear the list. Your files stay in place.
        </p>
        <p>Save drafts before turning off unfinished work. This can remove edit and scan recovery.</p>
        <p>Temporary files may still be in use. Counts can overlap. Stopping Email Sandbox leaves stored mail in place.</p>
        <p>{{ protection.recovery }}</p>
        <p>{{ protection.draft }}</p>
        <p>{{ protection.capture }}</p>
      </details>
    </template>
  </div>
</template>
<style scoped>
.metrics {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 12px;
}
.metric {
  --accent: var(--action);
  display: grid;
  gap: 4px 10px;
  align-items: center;
  grid-template-columns: auto minmax(0, 1fr);
  padding: 12px;
  background: color-mix(in srgb, var(--sunken) 65%, var(--panel));
  border-radius: var(--r);
}
.metric:nth-child(2) {
  --accent: var(--tint-ink);
}
.metric:nth-child(3) {
  --accent: color-mix(in srgb, var(--action) 75%, var(--qh-mint));
}
.metric:nth-child(4) {
  --accent: var(--warn);
}
.symbol {
  display: grid;
  place-items: center;
  grid-row: 1/3;
  width: 36px;
  height: 36px;
  background: color-mix(in srgb, var(--accent) 10%, var(--panel));
  border-radius: var(--r);
  color: var(--accent);
}
.metric strong {
  font: 500 22px/1.1 var(--display);
  font-variant-numeric: tabular-nums;
}
.settings {
  display: flex;
  flex-wrap: wrap;
  gap: 8px 24px;
  align-items: center;
  font-size: 13px;
}
.settings span {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
.settings svg {
  color: var(--action);
}
.settings strong {
  font-weight: 500;
}
.metric:nth-child(4) .symbol {
  background: color-mix(in srgb, var(--qh-amber) 15%, var(--panel));
}
.metric:nth-child(2) .symbol {
  background: color-mix(in srgb, var(--qh-mint) 18%, var(--panel));
}
.btn.status {
  justify-self: start;
  color: var(--tint-ink);
  background: var(--tint);
  padding: 0 9px;
  font-size: 13px;
}
details summary {
  cursor: pointer;
  color: var(--action);
}
.status[aria-expanded='true'] svg:last-child {
  transform: rotate(90deg);
}
details p {
  color: var(--muted);
  line-height: 1.55;
  margin: 6px 0;
}
.check {
  display: flex;
  align-items: baseline;
  gap: 8px;
  margin: 8px 0;
}
.check input {
  flex: none;
}
.select {
  width: min(100%, 235px);
}
.care-actions .grow {
  flex-basis: 240px;
}
@container (max-width:860px) {
  .metrics {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }
}
</style>
