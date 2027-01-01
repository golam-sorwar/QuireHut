<script setup lang="ts">
import { inject } from 'vue';
import { folderControls } from '@/lib/system-care/review';
import { bytes, plural } from '@/lib/format';
import AppIcon from '@/components/AppIcon.vue';

defineProps<{ busy: boolean; visible: boolean; task: string }>();
const emit = defineEmits<{ cancel: [] }>();
const controls = inject(folderControls, null);
</script>

<template>
  <template v-if="controls">
    <div v-if="busy && controls.progress" class="care-card live" data-testid="sc-scan-progress">
      <div class="care-actions">
        <AppIcon name="folder" :size="21" />
        <div class="grow">
          <h3>
            {{
              controls.progress.waiting
                ? 'Waiting for other checks to finish'
                : controls.progress.paused
                  ? 'Check paused'
                  : 'Measuring your folder'
            }}
          </h3>
          <p class="hint">
            {{ plural(controls.progress.files, 'file') }} · {{ plural(controls.progress.directories, 'folder') }}
            <template v-if="controls.progress.skipped"> · {{ controls.progress.skipped }} skipped</template>
          </p>
        </div>
        <span class="care-value">{{
          controls.progress.files ? bytes(controls.progress.logical) + ' so far' : 'Measuring…'
        }}</span>
        <button type="button" class="btn" :disabled="!visible" data-testid="sc-scan-pause" @click="controls.pause()">
          <AppIcon :name="controls.progress.paused ? 'play' : 'pause'" :size="16" />
          {{ controls.progress.paused ? 'Resume' : 'Pause' }}
        </button>
        <button type="button" class="btn quiet" :disabled="!visible" @click="emit('cancel')">Stop check</button>
      </div>
      <p v-if="controls.progress.paused" class="hint">Resume within five minutes or the check will end with partial results.</p>
    </div>
    <div v-if="controls.trail.length || task === 'large' || task === 'copies'" class="care-actions">
      <div class="care-actions grow crumbs" role="group" aria-label="Parent folders">
        <template v-for="(label, index) in controls.trail" :key="index">
          <button type="button" class="btn quiet" :disabled="busy || !visible" @click="controls.back(index)">
            <bdi>{{ label }}</bdi>
          </button>
          <AppIcon name="chevron" :size="14" />
        </template>
        <bdi v-if="controls.trail.length" aria-current="location"><slot /></bdi>
      </div>
      <button
        class="btn quiet"
        type="button"
        data-testid="sc-reference"
        :disabled="busy || !visible || controls.protecting"
        :aria-pressed="controls.protected"
        :title="'Protect ' + controls.root + ' and all its subfolders until you change or clear this folder'"
        @click="controls.protect()"
      >
        <AppIcon :name="controls.protected ? 'lock' : 'unlock'" :size="16" />
        {{ controls.protected ? 'Reference protected' : 'Protect as reference' }}
      </button>
    </div>
    <p class="hint" v-if="controls.protected" role="status">
      <AppIcon name="shield" :size="16" /> Cleanup cannot move files inside <bdi>{{ controls.root }}</bdi> or its subfolders.
      Changing or clearing the chosen folder or closing this tab ends protection.
    </p>
  </template>
</template>
<style scoped>
.live {
  border-inline-start: 4px solid var(--action);
}
.crumbs {
  gap: 3px;
}
.crumbs button {
  min-width: 0;
  max-width: 100%;
  overflow-wrap: anywhere;
}
</style>
