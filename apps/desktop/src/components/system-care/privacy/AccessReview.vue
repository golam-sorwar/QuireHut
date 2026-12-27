<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { call } from '@/lib/bridge';
import { accessChecks } from '@/lib/system-care/privacy/model';

const props = defineProps<{ platform?: string }>();
const access = ref<keyof typeof accessChecks>('camera');
const pending = ref(false);
const message = ref('');
const canOpen = computed(
  () => ['windows', 'macos'].includes(props.platform ?? '') && !['extensions', 'clipboard'].includes(access.value),
);
async function openSettings() {
  if (!canOpen.value || pending.value) return;
  const choice = access.value;
  pending.value = true;
  message.value = '';
  try {
    await call('carePrivacySettings');
    if (choice === access.value) message.value = 'Review this permission in system settings. Nothing was changed here.';
  } catch {
    if (choice === access.value) message.value = 'Couldn’t open settings. Follow the directions above.';
  } finally {
    pending.value = false;
  }
}
const permission = ref('');
const activity = ref('');
watch([access, () => props.platform], () => {
  message.value = permission.value = activity.value = '';
});
const owner = computed(() => {
  if (access.value === 'extensions')
    return 'Open the extensions list for this browser profile. Check site access and private windows.';
  if (access.value === 'clipboard')
    return 'Check the clipboard manager and any device sharing options. Keep copied passwords private.';
  if (props.platform === 'macos')
    return 'In System Settings, review Privacy & Security for this app. Check site access separately in your browser.';
  if (props.platform === 'windows') return 'Open Privacy & security in Settings. Desktop apps may share a single access control.';
  if (props.platform === 'linux')
    return 'Check the desktop privacy settings and the app’s package permissions. Flatpak controls cover only sandboxed apps.';
  return 'Check the settings for the app, site and operating system separately.';
});
const advice = computed(() => {
  if (activity.value === 'unexpected') return 'Confirm which app is active. Save work and end unwanted sharing in that app.';
  if (permission.value === 'managed') return 'Leave managed access in place. Ask the administrator before changing it.';
  if (activity.value === 'expected') return 'Finish the current task before changing access.';
  if (permission.value === 'broad')
    return 'Consider access to just the selected item or site. Check the app still works afterwards.';
  if (permission.value === 'limited') return 'Confirm the exact scope. A missing indicator cannot prove an app is idle.';
  return 'Check the permission and recent activity separately.';
});
</script>

<template>
  <div class="care-grid">
    <section class="care-card">
      <div class="care-actions">
        <AppIcon name="lock" :size="19" />
        <h3>Choose access to review</h3>
      </div>
      <select v-model="access" class="select" aria-label="Permission to review">
        <option v-for="(check, key) in accessChecks" :key="key" :value="key">{{ check.title }}</option>
      </select>
      <p class="care-note">{{ owner }}</p>
      <p class="hint">{{ accessChecks[access].advice }}</p>
      <div v-if="canOpen" class="care-actions">
        <button type="button" class="btn" data-testid="sc-system-privacy" :disabled="pending" @click="openSettings">
          <AppIcon name="settings" :size="16" /> Open privacy settings
        </button>
      </div>
      <p v-if="message" class="hint" role="status">{{ message }}</p>
    </section>
    <section class="care-card">
      <div class="care-actions">
        <AppIcon name="checklist" :size="19" />
        <h3>What did you see?</h3>
      </div>
      <label class="field"
        ><span class="label">Permission</span>
        <select v-model="permission" class="select" data-testid="sc-access-scope">
          <option value="">Unknown</option>
          <option value="limited">Limited or off</option>
          <option value="broad">Broader than needed</option>
          <option value="managed">Managed by my organisation</option>
        </select>
      </label>
      <label class="field"
        ><span class="label">Recent use</span>
        <select v-model="activity" class="select" data-testid="sc-access-use">
          <option value="">Unknown</option>
          <option value="none">No use shown</option>
          <option value="expected">Expected activity</option>
          <option value="unexpected">Unexpected activity</option>
        </select>
      </label>
      <p role="status" :class="activity === 'unexpected' ? 'unexpected' : 'care-note'">{{ advice }}</p>
      <p class="hint">Based on your observations. No activity or clipboard contents were read.</p>
    </section>
  </div>
</template>
<style scoped>
.care-actions svg {
  color: var(--action);
}
.select {
  min-width: 0;
  width: 100%;
  text-overflow: ellipsis;
}
.unexpected {
  color: var(--warn);
  background: var(--warn-tint);
  border-radius: var(--r);
  padding: 10px 12px;
}
</style>
