<script setup lang="ts">
import { onUnmounted, ref } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { call } from '@/lib/bridge';
import { identify, notify, report } from '@/lib/store';
import { projectData, projectSource, type ProjectEdits, type ProjectStudio } from '@/lib/studioProject';
import ModalDialog from './ModalDialog.vue';
const props = defineProps<{
  studio: ProjectStudio;
  file: OpenedFile;
  pack: () => ProjectEdits | null;
  restore: (data: string, extras: OpenedFile[]) => boolean | 'tooLarge';
  disabled?: boolean;
}>();
const emit = defineEmits<{ kept: [] }>();
const busy = ref(false),
  choosing = ref(false);
let alive = true;
onUnmounted(() => {
  alive = false;
});
const incompatible = () =>
  notify(
    'Could not open this project',
    'Check that the studio, file and editing options match. Your current edits are unchanged.',
    'error',
  );
async function act(save: boolean) {
  if (busy.value || props.disabled) return;
  busy.value = true;
  const { studio, file } = props;
  const source = { handle: file.handle, revision: file.revision };
  const same = () =>
    alive &&
    !props.disabled &&
    studio === props.studio &&
    source.handle === props.file.handle &&
    source.revision === props.file.revision;
  const picked: OpenedFile[] = [];
  let used = false;
  try {
    const current = props.pack();
    if (save) {
      if (!current || !projectSource(file))
        return notify(
          'Check your project settings',
          'Use one saved source file, remove any separate album cover and check the highlighted fields.',
          'error',
        );
      const data = JSON.stringify({ source: projectSource(file), edits: current.data });
      if (await call('saveStudio', { studio, source, extras: current.extras, data })) {
        if (same() && JSON.stringify(current) === JSON.stringify(props.pack())) emit('kept');
        choosing.value = false;
        notify('Project saved', 'Reopen the original file and choose Project → Open project to continue.');
      }
      return;
    }
    const result = await call('loadStudio', { studio, source });
    if (!result || !same()) return;
    const edits = projectData(result[0], file);
    if (!edits) return incompatible();
    const revisions = result[1];
    if (revisions.length) {
      const files = await call('pickFiles', { many: true, kinds: ['image'] });
      if (!files.length) return;
      picked.push(...files);
      const required = new Set(revisions);
      if (files.length !== required.size || !files.every((f) => required.delete(f.revision))) return incompatible();
      for (const f of files) {
        const image = await identify(f);
        if (image.info?.type !== 'image' || image.revision !== f.revision) return incompatible();
        Object.assign(f, image);
      }
    }
    if (!same() || JSON.stringify(current) !== JSON.stringify(props.pack()))
      return notify('The edits changed', 'Open the project again to continue.');
    const restored = props.restore(
      edits,
      revisions.map((r) => picked.find((f) => f.revision === r)!),
    );
    if (restored === 'tooLarge')
      return notify(
        'These changes won’t fit in Undo',
        'Your edits are unchanged. Save them and reopen the original in a fresh tab first.',
        'error',
      );
    if (!restored) return incompatible();
    used = true;
    emit('kept');
    choosing.value = false;
    notify('Project opened', 'Review the changes before exporting. Undo restores the previous settings.');
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
    if (!used && picked.length) void call('forget', { handles: picked.map((f) => f.handle) }).catch(report);
  }
}
</script>
<template>
  <button type="button" class="btn" :disabled="disabled || busy" aria-haspopup="dialog" @click="choosing = true">Project</button>
  <ModalDialog v-if="choosing" title="Project" @close="!busy && (choosing = false)">
    <div class="stack">
      <strong class="clip">{{ file.name }}</strong>
      <p>
        Save your edits in a new .qhstudio file. Keep the original in place. The project includes text and settings, so share the
        exported copy when they are private.
      </p>
      <p>
        Opening a project replaces the current settings. You can undo this change.<template v-if="studio === 'image'">
          If asked, select all the pictures you placed on the original. Check privacy covers before exporting.</template
        >
      </p>
      <div class="actions">
        <button type="button" class="btn" :disabled="busy" @click="choosing = false">Cancel</button>
        <button type="button" class="btn" :disabled="busy || disabled" @click="act(false)">Open project</button>
        <button type="button" class="btn primary" :disabled="busy || disabled" @click="act(true)">Save project</button>
      </div>
    </div>
  </ModalDialog>
</template>
