<script setup lang="ts">
import { computed, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { bytes } from '@/lib/format';
import { reviewTemporaryWork } from '@/lib/system-care/cleanup/model';
import type { SystemCareContext, SystemCareRequest } from '@/lib/system-care/contract';
import DeviceOverview from '../DeviceOverview.vue';
import CacheReview from './CacheReview.vue';

const props = defineProps<{ context: SystemCareContext }>();
const emit = defineEmits<{ request: [request: SystemCareRequest] }>();
const review = computed(() => (props.context.snapshot ? reviewTemporaryWork(props.context.snapshot) : null));
const icons = ['doc', 'save', 'batch', 'history', 'folder'] as const;
const empty = computed(() => {
  const current = review.value;
  return current && !current.partial && current.workspace === 0 && current.counts.every((item) => item.value === 0);
});
const showCounts = ref(false);
const checks = [
  { section: 'storage', icon: 'folder', label: 'Review storage' },
  { section: 'privacy', icon: 'lock', label: 'Browser cache' },
  { section: 'maintenance', icon: 'checklist', label: 'Check space for a job' },
  { section: 'performance', icon: 'sliders', label: 'Unfinished jobs' },
] as const;
</script>

<template>
  <div class="care-panel" data-testid="sc-cleanup-panel">
    <CacheReview :context="context" @request="emit('request', $event)">
      <DeviceOverview :context="context" @request="emit('request', $event)" />
      <template #protected>
        <div class="care-card">
          <div class="care-actions">
            <AppIcon name="shield" :size="21" />
            <h3 class="grow">Protected work</h3>
            <span v-if="review?.partial" class="badge warn">Partial review</span>
            <button
              v-if="empty"
              type="button"
              class="btn quiet status"
              :aria-expanded="showCounts"
              @click="showCounts = !showCounts"
            >
              <AppIcon name="check" :size="16" />No pending work<AppIcon name="chevron" :size="15" />
            </button>
            <button
              type="button"
              class="btn quiet"
              data-testid="sc-cleanup-review"
              :disabled="context.busy || !context.visible"
              @click="emit('request', { type: 'refresh' })"
            >
              <AppIcon name="retry" :size="16" />{{ context.busy ? 'Reviewing…' : 'Review temporary work' }}
            </button>
          </div>
          <template v-if="review">
            <p v-if="context.snapshot?.scratchMissing" class="care-note">
              Your chosen temporary folder is unavailable. The current workspace may be in a different folder.
            </p>
            <ul v-show="!empty || showCounts" class="counts">
              <li v-for="(item, index) in review.counts" :key="item.label">
                <div class="row">
                  <AppIcon :name="icons[index] ?? 'lock'" :size="19" />
                  <strong class="care-value num">{{ item.value === null ? '—' : item.value.toLocaleString() }}</strong>
                </div>
                <span class="hint">{{ item.label }}</span>
              </li>
            </ul>
            <p v-if="context.snapshot?.draftCount" class="care-note">
              Save pending results in their original tool. A temporary copy may be the only one.
            </p>
            <details>
              <summary>Why is this work protected?</summary>
              <div class="stack hint">
                <p>
                  Temporary workspace · {{ review.workspace === null ? 'Unknown' : bytes(review.workspace) }} · Reclaimable space
                  unknown
                </p>
                <p>{{ review.workspaceReason }}</p>
                <p>
                  Workspace files eligible to move · None verified. They can still be in use. Counts can overlap. A dash means the
                  count is unavailable.
                </p>
                <p>
                  Check Home for unsaved work and Recent captures for recordings. Previews, print jobs, pending sync, interrupted
                  captures and offline copies stay protected.
                </p>
              </div>
            </details>
          </template>
          <p v-else-if="!context.busy && !context.error" class="hint">Review temporary work to check what QuireHut protects.</p>
        </div>
        <section class="tools" aria-label="Related checks">
          <button
            v-for="check in checks"
            :key="check.section"
            type="button"
            class="btn"
            :data-testid="check.section === 'maintenance' ? 'sc-plan-job' : undefined"
            @click="emit('request', { type: 'navigate', section: check.section })"
          >
            <AppIcon :name="check.icon" :size="19" />
            <span class="grow">{{ check.label }}</span>
            <AppIcon name="chevron" :size="16" />
          </button>
        </section>
      </template>
    </CacheReview>
  </div>
</template>

<style scoped>
.counts {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(126px, 100%), 1fr));
  gap: 8px;
}
.counts li {
  padding: 12px;
  background: var(--canvas);
  border-radius: var(--r);
}
.counts .row {
  margin-bottom: 5px;
}
svg,
summary {
  color: var(--action);
}
summary {
  cursor: pointer;
}
details[open] summary {
  margin-bottom: 10px;
}
.btn.status {
  color: var(--tint-ink);
  background: var(--tint);
  padding: 0 9px;
  font-size: 13px;
}
.status[aria-expanded='true'] svg:last-child {
  transform: rotate(90deg);
}
.tools {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(196px, 100%), 1fr));
  gap: 10px;
}
.tools .btn {
  justify-content: flex-start;
  min-height: 60px;
  text-align: left;
  white-space: normal;
  padding: 10px 12px;
}
.tools .btn:hover {
  border-color: var(--action);
}
.tools svg:first-child {
  box-sizing: content-box;
  padding: 8px;
  border-radius: var(--r);
  background: var(--tint);
}
.tools svg:last-child {
  color: var(--muted);
}
</style>
