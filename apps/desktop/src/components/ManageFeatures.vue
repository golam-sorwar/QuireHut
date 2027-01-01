<script setup lang="ts">
import { ref } from 'vue';
import {
  changing,
  featureError,
  features,
  refreshFeatures,
  resetFeatureSettings,
  type Change,
  type Feature,
} from '@/lib/features';
import { openTool } from '@/lib/store';
import AppIcon from './AppIcon.vue';
import ModalDialog from './ModalDialog.vue';

const pending = ref<Feature | 'reset'>();
const cards = [
  {
    id: 'browser',
    key: 'browser',
    icon: 'browser',
    name: 'Browser',
    summary: 'Open websites in tabs, with bookmarks, downloads and separate profiles. It connects when you open an address.',
    runtime:
      'Enabling Browser opens no pages. Websites you open can store cookies and connect to other services, as in any browser. Where this computer cannot show websites, Browser offers your default browser. Disabling removes it from Tools while keeping your saved data. Your choice carries over across updates.',
  },
  {
    id: 'writing-assistant',
    key: 'writing',
    icon: 'pen',
    name: 'Writing Assistant',
    summary:
      'Select text and right-click in the Browser draft or Markdown Studio’s source view. On Linux this also works in plain text boxes of websites. Review suggestions before replacing text.',
    runtime:
      'Basic edits use English rules on this computer. For AI in Browser, choose Local Ollama and enter an installed model name. Generate and Regenerate send your selection and instructions to that service.',
  },
  {
    id: 'sample-guide',
    key: 'guide',
    icon: 'book',
    name: 'Browser guide',
    summary: 'Keep a local copy of the browsing, privacy and writing instructions. Restore it offline at any time.',
    runtime: '',
  },
] as const;
const browserLabels = { ready: 'Enabled', disabled: 'Off', unavailable: 'Unavailable in this version' };
const labels = {
  ready: 'Ready',
  disabled: 'Disabled',
  setup: 'Setup needed',
  removed: 'Removed',
  repair: 'Repair needed',
};
async function change(id: Feature, action: Change) {
  if (changing.value) return;
  await refreshFeatures(id, action);
}
function confirm() {
  const action = pending.value;
  pending.value = undefined;
  if (action === 'reset') void resetFeatureSettings();
  else if (action) void change(action, action === 'sample-guide' ? 'remove' : 'disable');
}
</script>
<template>
  <div class="features" :aria-busy="changing">
    <div v-if="featureError" role="alert" class="row wrap">
      <span class="grow">{{ featureError }}</span>
      <button class="btn" :disabled="changing" @click="refreshFeatures()">Retry</button>
      <button v-if="!features" class="btn danger" :disabled="changing" @click="pending = 'reset'">Reset feature settings…</button>
    </div>
    <template v-if="features">
      <div class="meta row wrap">
        <strong>Installed features</strong><span>Version {{ features.version }}</span>
      </div>
      <article v-for="card in cards" :key="card.id">
        <header class="row wrap">
          <span class="symbol"><AppIcon :name="card.icon" :size="19" /></span>
          <h3 class="grow">{{ card.name }}</h3>
          <span class="state" :class="{ ready: features[card.key] === 'ready' }">
            {{ card.id === 'browser' ? browserLabels[features.browser] : labels[features[card.key]] }}
          </span>
        </header>
        <p v-if="card.id === 'browser' && features.browser === 'unavailable'">
          Browser isn’t available in this build or on this system. Use your default browser instead. Your saved Browser data stays
          on this device.
        </p>
        <p v-else-if="card.id === 'writing-assistant' && features.browser === 'unavailable'">
          Select text in Markdown Studio’s source view and right-click to review a rewrite before replacing it.
        </p>
        <p v-else>{{ card.summary }}</p>
        <template v-if="card.id === 'sample-guide'">
          <p class="meta">
            {{ features.guideBytes.toLocaleString() }} bytes installed · {{ features.guideSourceBytes.toLocaleString() }} source
            bytes kept in the app.
          </p>
          <p v-if="features.guide === 'repair'">The guide is missing or differs from the included copy. Repair to restore it.</p>
          <details v-if="features.guideText">
            <summary>Read the guide</summary>
            <p class="notes">{{ features.guideText }}</p>
          </details>
        </template>
        <p v-else-if="card.id === 'browser' && features.browser === 'unavailable'" class="meta">
          You can still use Writing Assistant in Markdown Studio.
        </p>
        <p v-else-if="card.id === 'writing-assistant' && features.browser === 'unavailable'" class="meta">
          Edits use English rules on this computer. Built in · Disabling frees no storage.
        </p>
        <p v-else class="meta">{{ card.runtime }} Built in · Disabling frees no storage.</p>
        <div class="row wrap">
          <button
            v-if="card.id === 'browser' && features.browser === 'ready'"
            class="btn primary"
            :disabled="changing"
            :aria-label="'Open ' + card.name"
            @click="openTool(card.id)"
          >
            Open
          </button>
          <button
            v-if="features[card.key] === 'setup' || features[card.key] === 'disabled'"
            class="btn primary"
            :disabled="changing"
            :aria-label="features[card.key] === 'setup' ? 'Enable Writing Assistant' : 'Enable ' + card.name"
            @click="change(card.id, 'enable')"
          >
            {{ features[card.key] === 'setup' ? 'Enable Writing Assistant' : 'Enable' }}
          </button>
          <button
            v-if="['ready', 'setup'].includes(features[card.key])"
            class="btn"
            :disabled="changing"
            :aria-label="'Disable ' + card.name"
            @click="
              card.id === 'sample-guide' || features[card.key] === 'setup' ? change(card.id, 'disable') : (pending = card.id)
            "
          >
            Disable
          </button>
          <template v-if="card.id === 'sample-guide'">
            <button v-if="features.guide === 'repair'" class="btn" :disabled="changing" @click="change(card.id, 'repair')">
              Repair
            </button>
            <button v-if="features.guide === 'removed'" class="btn" :disabled="changing" @click="change(card.id, 'reinstall')">
              Reinstall offline
            </button>
            <button v-else class="btn" :disabled="changing" @click="pending = card.id">Remove…</button>
          </template>
        </div>
      </article>
    </template>
    <p role="status" v-if="changing">Checking feature settings…</p>
    <ModalDialog
      v-if="pending"
      :title="
        pending === 'reset'
          ? 'Reset feature settings?'
          : pending === 'sample-guide'
            ? 'Remove Browser guide?'
            : pending === 'browser'
              ? 'Disable Browser?'
              : 'Disable Writing Assistant?'
      "
      @close="pending = undefined"
    >
      <p v-if="pending === 'reset'">
        Restore default feature settings. Browser stays off, Writing Assistant needs setup and the built-in guide returns. Saved
        Browser data stays on this device unless you separately discard a draft. An open Browser asks you to review work first.
      </p>
      <p v-else-if="pending === 'sample-guide'">
        Remove {{ features?.guideBytes.toLocaleString() }} bytes of local guide text. Disk space recovered may vary. The built-in
        copy stays available for offline restore.
      </p>
      <p v-else-if="pending === 'browser'">
        Browser asks you to review drafts, temporary sessions and downloads before closing. Keep open or Send to Studio cancels
        disabling. Saved Browser data stays on this device unless you separately discard a draft.
      </p>
      <p v-else>Cancel pending suggestions in Browser and Markdown Studio. Your existing text stays unchanged.</p>
      <div class="actions">
        <button class="btn" autofocus @click="pending = undefined">Cancel</button>
        <button class="btn danger" @click="confirm">
          {{ pending === 'reset' ? 'Reset feature settings' : pending === 'sample-guide' ? 'Remove guide' : 'Disable' }}
        </button>
      </div>
    </ModalDialog>
  </div>
</template>
<style scoped>
.features,
article {
  display: grid;
  gap: 14px;
  min-width: 0;
}
article {
  border: 1px solid var(--line);
  border-radius: 16px;
  background: var(--panel);
  padding: clamp(14px, 2vw, 22px);
  gap: 10px;
}
h3,
p {
  margin: 0;
  line-height: 1.55;
}
h3 {
  font-size: 16px;
}
.symbol {
  display: grid;
  place-items: center;
  background: var(--tint);
  color: var(--tint-ink);
  width: 34px;
  height: 34px;
  border-radius: 11px;
}
.meta,
.state {
  font-size: 13px;
  color: var(--muted);
}
.state {
  padding: 4px 10px;
  background: var(--sunken);
  border-radius: 14px;
  font-weight: 600;
}
.ready {
  background: var(--tint);
  color: var(--tint-ink);
}
summary {
  cursor: pointer;
  color: var(--action);
  font-weight: 600;
}
.notes {
  margin-top: 12px;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
</style>
