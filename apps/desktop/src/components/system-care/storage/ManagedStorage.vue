<script setup lang="ts">
import { computed, ref } from 'vue';
import type { CareRow } from '@/bindings/CareRow';
import { call } from '@/lib/bridge';
import { copyText } from '@/lib/clipboard';
import CareIcon from '../CareIcon.vue';

const props = defineProps<{ platform?: string; enabled: boolean; rows: CareRow[] }>();
const checks: [string, string, string][] = [
  ['Boot files', 'Current kernel', 'uname -r'],
  ['System logs', 'Journal size', 'journalctl --disk-usage'],
  ['Snap packages', 'Installed and disabled revisions', 'snap list --all'],
  ['Flatpak runtimes', 'Installed runtimes', 'flatpak list --runtime'],
  ['Package downloads', 'Downloaded packages', 'du -sh /var/cache/apt/archives'],
];
function measured(name: string) {
  return props.rows.some((row) => row.name === name && row.files > 0);
}
const available = computed(() => checks.filter(([name]) => measured(name)));
const message = ref('');
const pending = ref(false);
async function settings() {
  if (!props.enabled || pending.value) return;
  pending.value = true;
  message.value = '';
  try {
    await call('careStorageSettings');
  } catch {
    message.value = 'Open Settings → System → Storage in Windows.';
  } finally {
    pending.value = false;
  }
}
async function copy(command: string) {
  if (!props.enabled) return;
  message.value = (await copyText(command)) ? 'Copied.' : 'Select the command to copy it.';
}
</script>
<template>
  <div v-if="platform === 'windows'" class="managed">
    <CareIcon name="gear" />
    <div>
      <p v-if="measured('Previous Windows')">Removing your previous Windows installation takes away the option to go back.</p>
      <button class="btn quiet" type="button" :disabled="!enabled || pending" @click="settings">
        Open Windows Storage settings
      </button>
      <span role="status">{{ message }}</span>
    </div>
  </div>
  <details v-else-if="platform === 'linux' && available.length">
    <summary>Check with your system</summary>
    <p>These are total sizes. Your package manager decides what can be removed. Copy a read-only check to use in a terminal.</p>
    <div v-for="[area, title, command] in available" :key="area" class="check">
      <span>{{ title }}</span><code>{{ command }}</code>
      <button class="btn quiet" type="button" :disabled="!enabled" :aria-label="'Copy ' + title" @click="copy(command)">
        Copy
      </button>
    </div>
    <span role="status">{{ message }}</span>
  </details>
</template>
<style scoped>
.managed,
.check {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
  padding: 6px 0;
}
.managed img {
  width: 48px;
}
.managed div {
  flex: 1;
  min-width: 150px;
}
summary {
  cursor: pointer;
  padding: 8px 0;
}
code {
  user-select: text;
  overflow-wrap: anywhere;
}
.check span {
  flex: 1;
  min-width: 130px;
}
</style>
