<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { SystemCareSnapshot } from '@/lib/system-care/contract';
import { helpReport } from '@/lib/system-care/maintenance/guidance';
import { openTool } from '@/lib/store';
import { copyText } from '@/lib/clipboard';
import CareIcon from '../CareIcon.vue';

const props = defineProps<{ snapshot: SystemCareSnapshot | null; busy: boolean }>();
const emit = defineEmits<{ refresh: [] }>();
const summary = computed(() => props.snapshot && helpReport(props.snapshot));
const gentle = ref(true);
const message = ref('');
watch(summary, () => (message.value = ''));
async function copy() {
  const reading = summary.value;
  if (!reading || props.busy || gentle.value) return;
  const ok = await copyText([...reading.lines, reading.step].join('\n'));
  if (reading === summary.value)
    message.value = ok ? 'Copied to the clipboard.' : 'Couldn’t copy. Select the text to copy it yourself.';
}
</script>
<template>
  <section class="care-card" data-testid="sc-help-someone">
    <div class="care-actions">
      <CareIcon name="fix" class="art" />
      <label class="grow care-actions"><input v-model="gentle" type="checkbox" />One step at a time</label>
      <button type="button" class="btn" :disabled="busy" @click="emit('refresh')">Check again</button>
    </div>
    <template v-if="summary && !busy">
      <h3 class="advice">{{ summary.step }}</h3>
      <template v-if="!gentle">
        <ul class="care-list selectable">
          <li v-for="line in summary.lines" :key="line">{{ line }}</li>
        </ul>
        <p class="hint">
          Only these readings and the advice above will be copied. Names stay private. Your clipboard may sync to other devices.
        </p>
        <div class="care-actions">
          <button type="button" class="btn primary" @click="copy">Copy report</button>
          <p role="status">{{ message }}</p>
        </div>
      </template>
      <div v-else class="care-actions">
        <button class="btn primary" type="button" @click="gentle = false">Preview a report</button>
      </div>
    </template>
    <p v-else role="status">{{ busy ? 'Checking…' : 'Check again for a current reading.' }}</p>
    <details>
      <summary>Backups and moving to a new computer</summary>
      <div class="steps">
        <p>
          Last successful backup unknown. Check the latest date in
          {{
            snapshot?.platform === 'macos'
              ? 'Time Machine'
              : snapshot?.platform === 'windows'
                ? 'File History or your backup app'
                : 'your backup app'
          }}.
        </p>
        <p>
          Save unfinished work. Choose the files to take and a separate drive. Review the list in Copy files safely and keep the
          originals.
        </p>
        <p class="hint">
          After the copy is compared, review anything skipped. Open the new copies on the other computer before changing the
          originals.
        </p>
        <div>
          <button class="btn" type="button" data-testid="sc-family-transfer" :disabled="busy" @click="openTool('copy-files')">
            Open Copy files safely
          </button>
        </div>
      </div>
    </details>
  </section>
</template>
<style scoped>
.steps {
  display: grid;
  gap: 12px;
  padding-top: 12px;
}
summary {
  cursor: pointer;
}
.art {
  width: 58px;
  height: 58px;
}
.advice {
  font-size: clamp(20px, 3vw, 34px);
  line-height: 1.2;
  max-width: 28ch;
}
</style>
