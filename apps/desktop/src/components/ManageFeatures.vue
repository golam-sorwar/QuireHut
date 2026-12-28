<script setup lang="ts">
import { ref } from 'vue';
import { changing, featureError, features, refreshFeatures, type Change, type Feature } from '@/lib/features';
import { openTool } from '@/lib/store';
import AppIcon from './AppIcon.vue';
import ModalDialog from './ModalDialog.vue';

const pending = ref<Feature>();
const cards = [
  {
    id: 'browser',
    key: 'browser',
    icon: 'browser',
    name: 'Browser',
    summary:
      'Read public web pages or compare two built-in test sessions. Sites and search engines receive only requests you confirm.',
    runtime: 'Uses your system web engine. Temporary sessions end when closed.',
  },
  {
    id: 'writing-assistant',
    key: 'writing',
    icon: 'pen',
    name: 'Writing Assistant',
    summary:
      'Select text and right-click in the Browser draft, its sample app or Markdown Studio’s source view. Review every suggestion before replacing text.',
    runtime:
      'Markdown uses simple English rules. In Browser, choose Local Ollama and enter an installed model name to use local AI. Generate and Regenerate send your selection and instructions to that service.',
  },
  {
    id: 'sample-guide',
    key: 'guide',
    icon: 'book',
    name: 'Practice notes',
    summary: 'A removable sample for trying these tools. Restore it offline at any time.',
    runtime: '',
  },
] as const;
const labels = { ready: 'Ready', disabled: 'Disabled', setup: 'Setup needed', removed: 'Removed', repair: 'Repair needed' };
async function change(id: Feature, action: Change) {
  if (changing.value) return;
  await refreshFeatures(id, action);
}
function confirm() {
  const id = pending.value;
  pending.value = undefined;
  if (id) void change(id, id === 'sample-guide' ? 'remove' : 'disable');
}
</script>
<template>
  <div class="features" :aria-busy="changing">
    <div v-if="featureError" role="alert" class="row wrap">
      <span class="grow">{{ featureError }}</span><button class="btn" :disabled="changing" @click="refreshFeatures()">
        Retry
      </button>
    </div>
    <template v-if="features">
      <div class="meta row wrap">
        <strong>Feature preview</strong><span>Version {{ features.version }}</span>
      </div>
      <article v-for="card in cards" :key="card.id">
        <header class="row wrap">
          <span class="symbol"><AppIcon :name="card.icon" :size="19" /></span>
          <h3 class="grow">{{ card.name }}</h3>
          <span class="state" :class="{ ready: features[card.key] === 'ready' }">{{ labels[features[card.key]] }}</span>
        </header>
        <p>{{ card.summary }}</p>
        <template v-if="card.id === 'sample-guide'">
          <p class="meta">
            {{ features.guideBytes.toLocaleString() }} bytes installed · {{ features.guideSourceBytes.toLocaleString() }} source
            bytes kept in the app.
          </p>
          <p v-if="features.guide === 'repair'">
            The notes are missing or differ from the included copy. Repair to restore the original.
          </p>
          <details v-if="features.guideText">
            <summary>Read practice notes</summary>
            <p class="notes">{{ features.guideText }}</p>
          </details>
        </template>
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
        pending === 'sample-guide'
          ? 'Remove practice notes?'
          : pending === 'browser'
            ? 'Disable Browser?'
            : 'Disable Writing Assistant?'
      "
      @close="pending = undefined"
    >
      <p v-if="pending === 'sample-guide'">
        Remove {{ features?.guideBytes.toLocaleString() }} bytes of local notes. Disk space recovered may vary. The built-in copy
        stays available for offline restore.
      </p>
      <p v-else-if="pending === 'browser'">
        Copy your draft first. Closing Browser ends both temporary sessions and discards any draft in that window.
      </p>
      <p v-else>Cancel pending suggestions in Browser and Markdown Studio. Your existing text stays unchanged.</p>
      <div class="actions">
        <button class="btn" autofocus @click="pending = undefined">Cancel</button>
        <button class="btn danger" @click="confirm">{{ pending === 'sample-guide' ? 'Remove notes' : 'Disable' }}</button>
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
