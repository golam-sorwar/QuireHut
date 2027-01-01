<script setup lang="ts">
import { ref } from 'vue';
import { saveSettings, savingSettings, settings } from '@/lib/store';
import ChangeTimeline from './cleanup/ChangeTimeline.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { bytes } from '@/lib/format';
defineProps<{ page: 'history' | 'ignore' }>();
const emit = defineEmits<{ close: [] }>();
const removing = ref(false);
const amount = (n: number | null) => (n === null ? 'Incomplete' : bytes(n));
</script>
<template>
  <ModalDialog :title="page === 'history' ? 'Care Check history' : 'Always leave'" @close="emit('close')">
    <template v-if="page === 'history'">
      <ChangeTimeline />
      <label class="row"
        ><input
          type="checkbox"
          :checked="settings.keepCareTotals"
          :disabled="!!savingSettings"
          @change="saveSettings({ keepCareTotals: !settings.keepCareTotals })"
        />Remember the last 24 checks</label
      >
      <p class="hint">
        Only dates and size totals stay on this device. Turning this off stops new entries. Existing readings stay until cleared.
      </p>
      <div v-if="settings.careTotals.length" class="scroll readings">
        <table>
          <thead>
            <tr>
              <th>Checked</th>
              <th>Caches</th>
              <th>Browsers</th>
              <th>Recovery</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="r in settings.careTotals" :key="r.at">
              <td>{{ new Date(r.at).toLocaleString() }}</td>
              <td>{{ amount(r.caches) }}</td>
              <td>{{ amount(r.browser) }}</td>
              <td>{{ amount(r.held) }}</td>
            </tr>
          </tbody>
        </table>
      </div>
      <p v-else>No checks saved.</p>
      <button
        v-if="settings.careTotals.length"
        type="button"
        class="btn"
        :disabled="!!savingSettings"
        @click="removing ? saveSettings({ careTotals: [] }) : (removing = true)"
      >
        {{ removing ? 'Confirm clear history' : 'Clear history…' }}
      </button>
    </template>
    <template v-else>
      <label class="row"
        ><input
          type="checkbox"
          data-testid="sc-home-choice"
          :checked="settings.careFolderChoice === true"
          :disabled="!!savingSettings"
          @change="saveSettings({ careFolderChoice: settings.careFolderChoice !== true })"
        />Look at my folders and connected drives to explain space</label
      >
      <p class="hint">Only names and sizes are checked. Turn this off to forget the current map.</p>
      <label class="row"
        ><input
          type="checkbox"
          data-testid="sc-save-map-choice"
          :checked="settings.careSaveMap === true"
          :disabled="!!savingSettings || settings.careFolderChoice !== true"
          @change="saveSettings({ careSaveMap: settings.careSaveMap !== true })"
        />Remember the map of my drive on this computer</label
      >
      <p class="hint">Turn this off to delete the saved map.</p>
      <label class="row">
        <span>Auto-release held caches</span>
        <select
          class="select"
          aria-label="Auto-release held caches"
          :value="settings.careAutoReleaseDays ?? 0"
          :disabled="!!savingSettings"
          @change="
            (e) => {
              const v = Number((e.target as HTMLSelectElement).value);
              void saveSettings({ careAutoReleaseDays: v === 7 || v === 30 ? v : undefined });
            }
          "
        >
          <option :value="0">Off</option>
          <option :value="7">After 7 days</option>
          <option :value="30">After 30 days</option>
        </select>
      </label>
      <p class="hint" data-testid="sc-release-rule">
        Deletes held caches that rebuild themselves, and only those you move after you choose this. Each group keeps the date it
        was given, also if you change the days. Groups without a date stay. Off keeps everything. If you turn it on again, earlier
        dates count again.
      </p>
      <p>Ignored sources stay out of cleanup across Computer Care. You can still restore files from Recovery.</p>
      <ul class="care-list scroll readings" v-if="settings.careIgnored.length">
        <li v-for="name in settings.careIgnored" :key="name">
          <span class="grow">{{ name }}</span><button
            type="button"
            class="btn"
            :disabled="!!savingSettings"
            @click="saveSettings({ careIgnored: settings.careIgnored.filter((s) => s !== name) })"
          >
            Allow review
          </button>
        </li>
      </ul>
      <p v-else class="hint">Choose “Always leave this” when reviewing a source.</p>
    </template>
    <div class="care-actions"><button type="button" class="btn primary" @click="emit('close')">Done</button></div>
  </ModalDialog>
</template>
<style scoped>
.readings {
  max-height: 42vh;
  overflow: auto;
}
td,
th {
  padding: 7px 10px;
  text-align: left;
  font-size: 13px;
}
th {
  font-weight: 500;
}
td {
  border-top: 1px solid var(--line);
}
</style>
