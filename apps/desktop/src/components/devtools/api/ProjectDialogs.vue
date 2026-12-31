<script setup lang="ts">
import type { ApiProject } from '@/bindings/ApiProject';
import ModalDialog from '@/components/ModalDialog.vue';
import { apiLink } from '@/lib/sendTo/route';
import { useSession } from './session';
/** The questions about the project itself. Only one is open at a time. */
defineProps<{ recovery?: ApiProject; changed: boolean; discard: boolean }>();
const emit = defineEmits<{
  linked: [];
  recover: [];
  forget: [];
  copy: [];
  keep: [];
  discard: [];
  stay: [];
}>();
const { busy, sending, running, rename, renamed, renameFolder } = useSession();
</script>
<template>
  <ModalDialog v-if="rename" :title="rename.path ? 'Rename folder' : 'New folder'" @close="rename = undefined">
    <input
      v-model="renamed"
      class="input"
      aria-label="Folder name"
      :placeholder="rename.path ? 'Folder name' : 'Users / New'"
      @keydown.enter.stop.prevent="renameFolder"
      autofocus
    />
    <p class="hint">Use a different name from existing folders.</p>
    <div class="actions">
      <button type="button" class="btn" @click="rename = undefined">Cancel</button
      ><button type="button" class="btn primary" @click="renameFolder" :disabled="!renamed.trim()">Save folder</button>
    </div>
  </ModalDialog>
  <ModalDialog
    v-if="apiLink && !recovery && !discard && !busy && !sending && !running"
    title="Open linked request?"
    @close="apiLink = undefined"
  >
    <p>{{ apiLink.file.name }} · Request {{ apiLink.request }}</p>
    <p>Opening this project closes the current one and stops its mock server. No request will be sent.</p>
    <div class="actions">
      <button type="button" class="btn" @click="apiLink = undefined">Cancel</button>
      <button type="button" class="btn primary" @click="emit('linked')">Open linked request</button>
    </div>
  </ModalDialog>
  <ModalDialog v-if="recovery" title="Recover unsaved work?" @close="emit('recover')">
    <p>{{ recovery.name }} was left unsaved. Secret values were left out.</p>
    <div class="actions">
      <button type="button" class="btn" autofocus @click="emit('recover')">Recover project</button>
      <button type="button" class="btn danger" @click="emit('forget')">Discard recovery</button>
    </div>
  </ModalDialog>
  <ModalDialog v-if="changed" title="The project changed outside QuireHut" @close="emit('keep')">
    <p>The original file has been moved or edited. Save a separate copy to keep both versions.</p>
    <div class="actions">
      <button type="button" class="btn" autofocus @click="emit('copy')">Save a copy</button>
      <button type="button" class="btn" @click="emit('keep')">Keep editing</button>
    </div>
  </ModalDialog>
  <ModalDialog v-if="discard" title="Discard this project’s changes?" @close="emit('stay')">
    <p>Unsaved edits and temporary secret values will be lost when you switch projects.</p>
    <div class="actions">
      <button class="btn danger" type="button" @click="emit('discard')">Discard changes</button>
      <button class="btn primary" type="button" autofocus @click="emit('stay')">Keep editing</button>
    </div>
  </ModalDialog>
</template>
