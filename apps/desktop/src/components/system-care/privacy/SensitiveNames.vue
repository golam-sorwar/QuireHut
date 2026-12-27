<script setup lang="ts">
import { ref, shallowRef, watch, onBeforeUnmount } from 'vue';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { sensitiveNames } from '@/lib/system-care/privacy/sensitive';
import { call } from '@/lib/bridge';
import { plural } from '@/lib/format';
import CareIcon from '../CareIcon.vue';

const props = defineProps<{ context: SystemCareContext }>();
const status = ref<'idle' | 'picking' | 'checking' | 'unavailable' | 'stopped'>('idle');
const result = shallowRef<ReturnType<typeof sensitiveNames>>();
const reveal = ref(false);
let request = 0;
let running = '';
function clear() {
  request++;
  if (running) void call('cancelSystemCare', { id: running }).catch(() => {});
  running = '';
  result.value = undefined;
  reveal.value = false;
  status.value = 'idle';
}
watch([() => props.context.visible, () => props.context.tabId], clear, { flush: 'sync' });
onBeforeUnmount(clear);
async function inspect() {
  if (!props.context.visible || props.context.busy || running || status.value === 'picking') return;
  clear();
  const mine = ++request;
  status.value = 'picking';
  let grant = '';
  let matches: ReturnType<typeof sensitiveNames> | undefined;
  try {
    const folder = await call('pickCareFolder');
    if (!folder) return;
    grant = folder.grant;
    if (request !== mine) return;
    if (!folder.folder || !grant) {
      status.value = 'unavailable';
      return;
    }
    running = props.context.tabId + '-privacy-' + mine;
    status.value = 'checking';
    const snapshot = await call('systemCare', { id: running, grant, recursive: false });
    if (request !== mine) return;
    if (!snapshot.folder) status.value = 'unavailable';
    else matches = sensitiveNames(snapshot.folder);
  } catch {
    if (request === mine) status.value = 'unavailable';
  } finally {
    if (grant)
      await call('forgetCareFolder', { grant }).catch(() => {
        if (request === mine) status.value = 'unavailable';
      });
    if (request === mine) {
      running = '';
      if (status.value !== 'unavailable') {
        result.value = matches;
        status.value = 'idle';
      }
    }
  }
}
</script>
<template>
  <section class="care-card" data-testid="sc-private-names">
    <div class="care-actions">
      <CareIcon name="privacy" class="art" />
      <div class="grow">
        <h3>Which files might be private?</h3>
        <p class="hint">Only names listed in the folder you choose. Files and subfolders stay closed.</p>
      </div>
      <button
        v-if="status === 'checking'"
        class="btn"
        type="button"
        @click="
          clear();
          status = 'stopped';
        "
      >
        Stop
      </button>
      <button
        v-else
        type="button"
        class="btn primary"
        :disabled="status === 'picking' || !context.visible || context.busy"
        data-testid="sc-private-pick"
        @click="inspect"
      >
        {{ result ? 'Check another folder' : 'Check a folder' }}
      </button>
    </div>
    <div role="status">
      <p v-if="status === 'unavailable'">Could not complete the check. Try a local folder you can open.</p>
      <p v-else-if="status === 'stopped'">Check stopped.</p>
      <p v-else-if="status === 'checking'">Checking names…</p>
      <template v-else-if="result">
        <p>
          {{
            result.entries.length
              ? plural(result.entries.length, 'possible match', 'possible matches')
              : result.checked
                ? 'No matches in the names checked.'
                : 'No file names to check.'
          }}
          · {{ plural(result.checked, 'file name') }} checked
        </p>
        <p class="hint">
          {{ result.partial ? 'Partial list. Some files were outside this check. ' : '' }}A name alone cannot tell you what is
          inside.
        </p>
      </template>
    </div>
    <div v-if="result" class="care-actions">
      <button v-if="result.entries.length" type="button" class="btn" :aria-expanded="reveal" @click="reveal = !reveal">
        {{ reveal ? 'Hide names' : 'Show names' }}
      </button>
      <button type="button" class="btn quiet" @click="clear">Clear review</button>
    </div>
    <ul class="care-list" v-if="result && reveal">
      <li v-for="(row, i) in result.entries" :key="i">
        <bdi class="grow">{{ row.name }}</bdi><span>{{ row.category }}</span>
      </li>
    </ul>
  </section>
</template>
<style scoped>
.art {
  width: 58px;
  height: 58px;
}
bdi {
  overflow-wrap: anywhere;
}
</style>
