<script setup lang="ts">
import { computed, ref, useTemplateRef } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import StudioScene from '@/components/work/StudioScene.vue';
import { choosePdf, shortcuts } from '@/editor/pdfMenus';
import { call } from '@/lib/bridge';
import { useVisible } from '@/lib/shortcuts';
import { history, openFiles, openTool, palette, pdfChoices, refreshHistory, reopen, report, settings } from '@/lib/store';
import { toolById } from '@/lib/tools';

const visible = useVisible();
const shelf = useTemplateRef<HTMLElement>('shelf');
const tasks = computed(shortcuts);
const query = ref('');
const recent = computed(() =>
  settings.keepRecents
    ? history.value.filter(
        (h) => h.file && /\.pdf$/i.test(h.name) && h.name.toLowerCase().includes(query.value.trim().toLowerCase()),
      )
    : [],
);
const actions = computed(() => [
  { label: 'Open PDF', run: choosePdf },
  ...(toolById('create-pdf') ? [{ label: 'Create PDF', run: () => openTool('create-pdf') }] : []),
  {
    label: 'Recent PDFs',
    run: () => {
      shelf.value?.scrollIntoView();
      shelf.value?.focus();
    },
  },
]);

async function forget(id: string) {
  await call('forgetHistory', { id }).catch(report);
  await refreshHistory();
}

function useFiles(action: 'open' | 'merge' | 'compare') {
  const files = pdfChoices.value;
  pdfChoices.value = [];
  if (action === 'open') void openFiles(files, 'view');
  else openTool(action, files);
}
</script>
<template>
  <section class="library scroll" data-studio="pdf">
    <StudioScene kind="pdf" :actions="actions" :style="{ height: 'max(320px, 52%)' }" />
    <div class="shelf">
      <div class="row">
        <h2 class="grow">Start with</h2>
        <button type="button" class="btn quiet" @click="palette = true"><AppIcon name="search" :size="18" />Find a tool</button>
      </div>
      <div class="tasks">
        <button
          v-for="task in tasks"
          :key="task.id"
          type="button"
          class="task"
          :aria-label="task.label"
          @click="openTool(task.id)"
        >
          <AppIcon :name="task.icon" :size="18" />
          <span
            ><strong>{{ task.label }}</strong
            ><small class="muted">{{ task.description }}</small></span
          >
          <AppIcon name="chevron" :size="16" />
        </button>
      </div>
      <div ref="shelf" tabindex="-1" class="row">
        <h2 class="grow">Recent PDFs</h2>
        <input
          v-if="settings.keepRecents"
          v-model="query"
          type="search"
          class="input"
          placeholder="Search by name"
          aria-label="Search recent PDFs"
        />
      </div>
      <p v-if="!settings.keepRecents" class="muted">Recent files are turned off in Settings.</p>
      <p v-else-if="!recent.length" class="muted">
        {{ query ? 'No matching PDFs. Try another part of the name.' : 'PDFs you open will appear here.' }}
      </p>
      <div v-for="item in recent" :key="item.id" class="row recent">
        <button type="button" class="btn quiet grow" @click="reopen(item)">
          <AppIcon name="doc" :size="18" /><span class="clip grow" dir="auto">{{ item.name }}</span>
          <span class="muted">{{ new Date(item.at * 1000).toLocaleDateString() }}</span>
        </button>
        <button
          type="button"
          class="icon-btn"
          title="Remove from list"
          :aria-label="'Remove ' + item.name + ' from list'"
          @click="forget(item.id)"
        >
          <AppIcon name="close" :size="16" />
        </button>
      </div>
    </div>
    <ModalDialog v-if="visible && pdfChoices.length" :title="'Open ' + pdfChoices.length + ' files'" @close="pdfChoices = []">
      <p v-for="file in pdfChoices" :key="file.handle" class="clip" dir="auto">{{ file.name }}</p>
      <div class="actions">
        <button type="button" class="btn" @click="pdfChoices = []">Cancel</button>
        <button
          v-if="pdfChoices.length === 2 && pdfChoices.every((f) => f.info?.type === 'pdf') && toolById('compare')"
          type="button"
          class="btn"
          @click="useFiles('compare')"
        >
          Compare PDFs
        </button>
        <button v-if="toolById('merge')" type="button" class="btn" @click="useFiles('merge')">Merge</button>
        <button type="button" class="btn primary" @click="useFiles('open')">Open separately</button>
      </div>
    </ModalDialog>
  </section>
</template>
<style scoped>
.library {
  height: 100%;
  background: var(--panel);
}
.shelf {
  max-width: 1088px;
  margin: auto;
  padding: var(--gap-5);
}
h2 {
  font-size: var(--text-xl);
}
.shelf .row {
  flex-wrap: wrap;
}
.shelf .input {
  max-width: min(100%, 220px);
}
.shelf p {
  margin-block: var(--gap-4);
}
.tasks {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 168px), 1fr));
  gap: var(--gap-3);
  margin: var(--gap-3) 0 var(--gap-5);
}
.task {
  display: flex;
  align-items: center;
  gap: var(--gap-2);
  background: var(--panel);
  color: inherit;
  text-align: left;
  border: 1px solid var(--line);
  border-radius: var(--r);
  padding: var(--gap-4) var(--gap-3);
  cursor: pointer;
}
.task:hover {
  background: var(--light);
  color: var(--accent);
}
.task span {
  flex: 1;
}
.task small {
  display: block;
  margin-top: var(--gap-1);
  font-size: var(--text-s);
}
.recent {
  border-bottom: 1px solid var(--line);
  padding-block: var(--gap-2);
}
.recent .grow {
  text-align: start;
  min-width: 0;
}
</style>
