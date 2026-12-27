<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef } from 'vue';
import type { CareFileUse } from '@/bindings/CareFileUse';
import AppIcon from '@/components/AppIcon.vue';
import { call } from '@/lib/bridge';
import CareIcon from '../CareIcon.vue';

const props = defineProps<{ platform?: string; busy: boolean }>();
const drive = computed(() => props.platform === 'linux' || props.platform === 'macos' || props.platform === 'windows');
const pending = ref(false);
const failed = ref(false);
const result = shallowRef<CareFileUse>();
let alive = true;
onBeforeUnmount(() => (alive = false));

async function choose(volume: boolean) {
  if (pending.value || props.busy || (volume && !drive.value)) return;
  failed.value = false;
  result.value = undefined;
  pending.value = true;
  try {
    const row = volume ? await call('careVolumeUse') : await call('careFileUse');
    if (!alive || !row) return;
    if (
      row.volume !== volume ||
      !Array.isArray(row.applications) ||
      row.applications.length > 24 ||
      !row.name ||
      /[\\/]/u.test(row.name) ||
      row.applications.some((app) => !app || /[\\/\n\r]| --/u.test(app))
    ) {
      failed.value = true;
      return;
    }
    result.value = row;
  } catch {
    if (alive) failed.value = true;
  } finally {
    if (alive) pending.value = false;
  }
}
</script>
<template>
  <div class="file-use">
    <div class="care-actions">
      <CareIcon name="apps" class="art" />
      <div class="grow">
        <h3>Which apps have it open?</h3>
        <p class="hint">
          {{
            drive
              ? 'Choose a local file or any folder on the drive you want to check.'
              : 'Choose a local file to check for open apps.'
          }}
        </p>
      </div>
    </div>
    <div class="care-actions">
      <button class="btn primary" type="button" :disabled="busy || pending" data-testid="sc-file-use" @click="choose(false)">
        <AppIcon name="search" :size="16" />Select a file
      </button>
      <button
        v-if="drive"
        class="btn"
        type="button"
        :disabled="busy || pending"
        data-testid="sc-volume-use"
        @click="choose(true)"
      >
        <AppIcon name="folder" :size="16" />{{ platform === 'windows' ? 'Apps running from a drive' : 'Check a drive' }}
      </button>
    </div>
    <div role="status" aria-live="polite">
      <p v-if="pending">Waiting for the local check…</p>
      <p v-else-if="failed">Couldn’t check this selection. Try again with a local file.</p>
      <div v-else-if="result" class="care-note">
        <h3>
          <bdi>{{ result.volume && platform === 'windows' ? 'Apps running from this drive' : result.name }}</bdi>
        </h3>
        <ul v-if="result.applications.length" class="holders">
          <li v-for="name in result.applications" :key="name" class="care-actions">
            <AppIcon name="desktop" :size="16" /><bdi>{{ name }}</bdi>
          </li>
        </ul>
        <p v-else>No app was identified in this check.</p>
        <p v-if="result.volume && platform === 'windows'">
          Partial check. Apps running elsewhere may still have files open here.
        </p>
        <p v-else-if="result.partial">Only part of the list could be checked.</p>
        <p class="hint">
          {{
            result.applications.length
              ? result.volume
                ? 'Save your work and close the listed apps normally.'
                : 'Save your work, close the item in the listed apps and try again.'
              : 'Other apps may still be using it.'
          }}
          {{ result.volume ? 'Use the system eject control before unplugging.' : 'An open file may still be editable.' }}
        </p>
      </div>
    </div>
  </div>
</template>
<style scoped>
.file-use {
  display: grid;
  gap: 12px;
  overflow-wrap: anywhere;
}
.art {
  width: 56px;
  height: 56px;
}
.holders {
  display: flex;
  flex-wrap: wrap;
  gap: 8px 18px;
  list-style: none;
  margin: 12px 0;
  padding: 0;
}
</style>
