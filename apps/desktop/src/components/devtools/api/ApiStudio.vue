<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted, ref, shallowRef, useSlots, watch } from 'vue';
import StudioScene from '@/components/work/StudioScene.vue';
import { apiInput, apiLink, chooseServer } from '@/lib/sendTo/route';
import { history, settings } from '@/lib/store';
import type { Start } from './ApiWorkspace.vue';
import { projectCovers } from './covers';
import { readDraft } from './draft';
/** The start screen of API Studio. The workspace is large and is fetched once the start screen can be seen. */
const props = defineProps<{ recoverable?: boolean }>();
const emit = defineEmits<{ dirty: [value: boolean]; projectName: [value: string]; exit: [] }>();
const slots = useSlots();
const load = () => import('./ApiWorkspace.vue');
const ApiWorkspace = defineAsyncComponent(load);
const landing = ref(!!props.recoverable),
  start = shallowRef<Start>();
onMounted(async () => {
  if (!landing.value) return;
  requestAnimationFrame(() => setTimeout(() => void load().catch(() => {})));
  // The workspace reads it again and offers it.
  // A draft that cannot be read opens the workspace as well, because the workspace says what is wrong.
  if (await readDraft().catch(() => true)) landing.value = false;
});
function begin(action: Start['action'], file?: Start['file']) {
  if (!landing.value) return;
  start.value = { action, file };
  landing.value = false;
}
const recentProjects = computed(() =>
  settings.keepRecents
    ? history.value.filter((h) => h.file && (/\.api\.json$/i.test(h.name) || projectCovers.has(h.name))).slice(0, 3)
    : [],
);
watch(
  [apiInput, apiLink, chooseServer],
  (asked) => {
    if (asked.some(Boolean)) landing.value = false;
  },
  { flush: 'sync', immediate: true },
);
</script>
<template>
  <StudioScene
    v-if="landing"
    kind="api"
    :actions="[
      { label: 'New project', run: () => begin('new') },
      { label: 'Open project', run: () => begin('open') },
      { label: 'Import', run: () => begin('import') },
      { label: 'Try an example', run: () => begin('example') },
    ]"
  >
    <div v-if="recentProjects.length" class="recent-projects">
      <button v-for="h in recentProjects" :key="h.id" type="button" class="clip" :title="h.name" @click="begin('open', h.file!)">
        <span class="methods" aria-hidden="true"
          ><span v-for="(verb, i) of projectCovers.get(h.name)" :key="i">{{ verb }}</span></span
        >{{ h.name }}
      </button>
    </div>
  </StudioScene>
  <ApiWorkspace
    v-else
    :recoverable="recoverable"
    :start="start"
    @dirty="emit('dirty', $event)"
    @project-name="emit('projectName', $event)"
    @exit="emit('exit')"
  >
    <template v-for="(_, name) in slots" :key="name" #[name]="shared"><slot :name="name" v-bind="shared ?? {}" /></template>
  </ApiWorkspace>
</template>
<style scoped>
.recent-projects {
  display: flex;
  gap: 12px;
  margin-top: 16px;
}
.recent-projects button {
  border: 1px solid #ffffff50;
  background: #ffffff14;
  font-size: 12px;
  text-align: left;
  max-width: 31%;
  padding: 12px;
  border-radius: 10px;
  color: white;
  cursor: pointer;
}
.methods {
  display: grid;
  font-size: 12px;
  line-height: 1.55;
  gap: 2px;
  min-width: 100px;
}
.methods:not(:empty) {
  margin-bottom: 4px;
}
.methods span {
  display: flex;
  align-items: center;
  gap: 8px;
}
.methods span:after {
  content: '';
  flex: 1;
  background: #ffffff90;
  height: 3px;
  border-radius: 3px;
}
</style>
