<script setup lang="ts">
import { ref } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { call } from '@/lib/bridge';
import { finished, jobs, notify, refreshHistory, report, type Tab } from '@/lib/store';

const props = defineProps<{ tab: Extract<Tab, { kind: 'document' }> }>();
const show = ref(false),
  busy = ref(false);
async function save(markdown: boolean) {
  if (busy.value) return;
  busy.value = true;
  const tab = props.tab;
  try {
    const stem = tab.file.name.replace(/\.[^.]+$/, '');
    const name = markdown ? stem + '.md' : stem + (/\.txt$/i.test(tab.file.name) ? '-copy.txt' : '.txt');
    const choice = await call('pickSave', { name });
    if (!choice) return;
    show.value = false;
    const job = (await call('officePreview', {
      ask: { act: 'text', session: tab.session.session, grant: choice.grant, markdown },
    })) as string;
    try {
      const result = await finished(job);
      const item = result.items[0];
      if (item?.error) throw item.error;
      if (result.state === 'cancelled') return;
      const output = item?.outputs.find((o) => o.saved);
      if (!output) {
        notify('No text was saved', 'Check that the document contains selectable text.', 'error');
        return;
      }
      await refreshHistory();
      notify('Saved ' + output.name, 'The original is unchanged.');
    } finally {
      await call('forgetJob', { job });
      jobs.delete(job);
    }
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <button type="button" class="btn" aria-haspopup="dialog" :disabled="busy" @click="show = true">
    {{ busy ? 'Exporting…' : 'Export text' }}
  </button>
  <Teleport to="body">
    <ModalDialog v-if="show" title="Export text" @close="show = false">
      <p>Save the text from every page of the preview. Pictures and private notes are left out.</p>
      <div class="actions">
        <button class="btn quiet" type="button" @click="show = false">Cancel</button>
        <button type="button" class="btn" :disabled="busy" @click="save(false)">Plain text</button>
        <button type="button" class="btn primary" :disabled="busy" @click="save(true)">Markdown</button>
      </div>
    </ModalDialog>
  </Teleport>
</template>
