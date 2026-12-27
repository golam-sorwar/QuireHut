<script setup lang="ts">
import { computed, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import AppInventoryReview from './AppInventoryReview.vue';
import { plural } from '@/lib/format';
import { currentApp, launchGuide } from '@/lib/system-care/apps/model';
import type { SystemCareContext, SystemCareRequest } from '@/lib/system-care/contract';

const props = defineProps<{ context: SystemCareContext }>();
const emit = defineEmits<{ request: [request: SystemCareRequest] }>();
const record = computed(() => (props.context.snapshot ? currentApp(props.context.snapshot) : null));
const questions = [
  { value: 'startup', icon: 'play' as const, label: 'Why does it open?' },
  { value: 'data', icon: 'shield' as const, label: 'What would remain?' },
];
const question = ref('startup');
const guide = computed(() => launchGuide(props.context.snapshot?.platform));
const trigger = ref(0);
</script>

<template>
  <div class="care-panel" data-testid="sc-apps-panel">
    <AppInventoryReview :context="context" @request="emit('request', $event)">
      <template #about>
        <div class="care-actions session">
          <span class="icon"><AppIcon name="desktop" :size="21" /></span>
          <div class="grow">
            <h3>
              QuireHut <span v-if="record" class="num selectable">{{ record.app.version }}</span>
            </h3>
            <span v-if="record" class="state"><span class="dot" />Running{{ record.system ? ' on ' + record.system : '' }}</span>
            <span v-else class="hint">{{ context.busy ? 'Checking this copy…' : 'Refresh to check this copy' }}</span>
          </div>
          <SegmentedControl v-model="question" named label="Investigate an app" :options="questions" />
        </div>

        <div v-if="question === 'startup'" class="care-grid">
          <section class="care-card">
            <h3>Email Sandbox</h3>
            <div class="measure" data-testid="sc-apps-projects">
              <span class="icon"><AppIcon name="mail" :size="21" /></span>
              <div>
                <p v-if="context.busy && !record" class="care-value">Checking…</p>
                <p v-else class="care-value">{{ record?.projects == null ? 'Unknown' : plural(record.projects, 'project') }}</p>
                <p class="hint">Set to start when QuireHut opens</p>
              </div>
            </div>
            <details>
              <summary><AppIcon name="settings" :size="16" /> Startup settings</summary>
              <p v-if="record?.projects == null">
                Check the saved values in Email Sandbox. Project names and messages stay private.
              </p>
              <p v-else-if="record.projects">
                This setting tells you which projects should start. It cannot confirm they started.
              </p>
              <p v-else>No project is set to start automatically. You can still start a project manually.</p>
              <p>
                In Email Sandbox, choose a project and open Connection setup. Under Project settings, expand Advanced settings,
                retention and projects. Check “Start automatically with QuireHut”.
              </p>
            </details>
          </section>
          <section class="care-card">
            <div class="care-actions">
              <AppIcon name="play" :size="17" />
              <h3 class="grow">Why QuireHut opened</h3>
              <span class="badge">Unknown</span>
            </div>
            <select v-model="trigger" class="select" aria-label="When did you notice it?" data-testid="sc-apps-trigger">
              <option v-for="(item, index) in guide" :key="item.label" :value="index">{{ item.label }}</option>
            </select>
            <details :open="trigger !== 0">
              <summary><AppIcon name="info" :size="16" /> What to check</summary>
              <p class="hint" aria-live="polite">{{ guide[trigger]?.advice }}</p>
            </details>
            <div class="care-actions">
              <button type="button" class="btn quiet" @click="emit('request', { type: 'navigate', section: 'performance' })">
                <AppIcon name="sliders" :size="16" />Running jobs
              </button>
            </div>
          </section>
        </div>

        <div v-else class="care-grid">
          <section class="care-card">
            <h3>Personal data</h3>
            <div class="measure">
              <span class="icon"><AppIcon name="doc" :size="21" /></span>
              <div>
                <p class="care-value">
                  {{ context.snapshot ? plural(context.snapshot.unsavedCount, 'unsaved document') : 'Unknown' }}
                </p>
                <p class="hint">Save drafts and check recovery copies first.</p>
              </div>
            </div>
            <div class="care-actions">
              <button type="button" class="btn" @click="emit('request', { type: 'navigate', section: 'privacy' })">
                <AppIcon name="shield" :size="16" /> Saved data
              </button>
              <button type="button" class="btn quiet" @click="emit('request', { type: 'navigate', section: 'storage' })">
                <AppIcon name="folder" :size="16" /> Storage
              </button>
            </div>
          </section>
          <section class="care-card">
            <div class="care-actions">
              <h3 class="grow">Shared components</h3>
              <span class="badge">Unverified</span>
            </div>
            <p class="hint">Keep shared helpers. Other apps or accounts may need them.</p>
            <details>
              <summary>Older entries</summary>
              <p>
                QuireHut upgrades can keep settings, history and unsaved work from FolioFern Studio. Files under the old name may
                still be in use.
              </p>
              <p>
                An icon can be a shortcut. A registration can point to an unplugged drive. Check the original installer or store
                before assuming a copy is installed or gone.
              </p>
            </details>
            <div class="care-actions">
              <button type="button" class="btn quiet" @click="emit('request', { type: 'navigate', section: 'maintenance' })">
                <AppIcon name="checklist" :size="16" /> Maintenance
              </button>
            </div>
          </section>
        </div>
      </template>
    </AppInventoryReview>
  </div>
</template>

<style scoped>
.session {
  padding: 4px 2px 0;
  gap: 12px;
}
.state {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--muted);
  font-size: 12px;
}
.dot {
  height: 7px;
  width: 7px;
  border-radius: 50%;
  background: var(--qh-mint);
}
.icon {
  display: grid;
  place-items: center;
  width: 40px;
  height: 40px;
  flex: none;
  border-radius: 12px;
  color: var(--tint-ink);
  background: var(--tint);
}
.measure {
  display: flex;
  align-items: center;
  gap: 12px;
  background: color-mix(in srgb, var(--qh-mint) 8%, var(--panel));
  border-radius: var(--r);
  padding: 14px;
}
.measure .icon {
  color: var(--action);
  background: color-mix(in srgb, var(--qh-mint) 15%, var(--panel));
}
.session h3,
.care-grid h3 {
  font-weight: 550;
}
.measure .care-value,
.seg :deep(button),
.care-grid .badge {
  font-weight: 500;
}
summary svg {
  vertical-align: middle;
}
.seg {
  min-width: 0;
  flex-wrap: wrap;
}
.seg :deep(button) {
  white-space: normal;
}
.select {
  min-width: 0;
  max-width: 100%;
}
summary {
  color: var(--action);
  cursor: pointer;
  font-weight: 500;
}
details p {
  margin-top: 8px;
  color: var(--muted);
}
</style>
