<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue';
import CareIcon from './CareIcon.vue';
import AppIcon from '@/components/AppIcon.vue';
import type { IconName } from '@/lib/icons';

interface Task {
  id: string;
  title: string;
  hint: string;
  icon: IconName;
  testId?: string;
  hidden?: boolean;
  disabled?: boolean;
}
const props = defineProps<{
  section: string;
  modelValue: string;
  items: readonly Task[];
  disabled?: boolean;
  detailTitle?: string;
  guidedTask?: string;
}>();
const emit = defineEmits<{ 'update:modelValue': [id: string] }>();
const active = computed(() => props.items.find((item) => item.id === props.modelValue));
const choices = computed(() => props.items.filter((item) => !item.hidden));
const root = ref<HTMLElement>();
const title = ref<HTMLElement>();
let received: string | undefined;
watch(
  [() => props.guidedTask, () => props.disabled],
  ([id, disabled]) => {
    if (!id) {
      received = undefined;
      return;
    }
    if (received === id) return;
    // Asked for while a change runs, the list would close the result as soon as it appears.
    if (id === 'tools' && disabled && props.modelValue === 'result') received = id;
    if (disabled) return;
    received = id;
    if (id === 'tools') {
      if (props.modelValue) emit('update:modelValue', '');
      return;
    }
    if (props.items.some((item) => item.id === id && !item.disabled)) emit('update:modelValue', id);
  },
  { immediate: true },
);
const pictures: Record<string, string> = {
  caches: 'clean',
  copies: 'document',
  recovery: 'safety',
  protected: 'privacy',
  extra: 'code',
  trash: 'package',
  app: 'apps',
  behind: 'gear',
  startup: 'speed',
  background: 'gear',
  data: 'folder',
  compare: 'space',
  about: 'document',
  watch: 'package',
  processes: 'apps',
  activity: 'speed',
  speed: 'overview',
  protect: 'privacy',
  previews: 'photo',
  moments: 'speed',
  using: 'gear',
  sharing: 'photo',
  recent: 'document',
  site: 'privacy',
  permissions: 'gear',
  records: 'folder',
  sensitive: 'privacy',
  help: 'fix',
  monitor: 'speed',
  ready: 'video',
  space: 'space',
  reminders: 'document',
  screen: 'clean',
  family: 'safety',
};

watch(
  () => props.modelValue,
  async (id, previous) => {
    await nextTick();
    const element = root.value;
    if (
      !element?.offsetWidth ||
      element.closest('[inert]') ||
      element.closest('[role="tabpanel"]')?.querySelector('[role="dialog"]')
    )
      return;
    const panel = element.closest('[role="tabpanel"]');
    if (panel) panel.scrollTop = 0;
    if (id) title.value?.focus({ preventScroll: true });
    else {
      const index = choices.value.findIndex((item) => item.id === previous);
      const focus =
        index === -1 ? panel?.querySelector<HTMLButtonElement>('.overview button') : element.querySelectorAll('button')[index];
      focus?.focus({ preventScroll: true });
    }
  },
);
</script>

<template>
  <div ref="root" class="tasks">
    <div v-if="modelValue" class="trail">
      <button
        type="button"
        class="btn quiet"
        data-testid="sc-task-back"
        :aria-label="'Back to ' + section"
        :disabled="disabled"
        @click="emit('update:modelValue', '')"
      >
        <AppIcon name="left" :size="18" />{{ section }}
      </button>
      <AppIcon name="chevron" :size="16" class="divider" />
      <h2 tabindex="-1" ref="title">
        <CareIcon :key="modelValue" class="detail-icon" :name="pictures[modelValue] ?? 'folder'" />
        <span>{{ detailTitle || active?.title || section }}</span>
      </h2>
      <slot name="actions" />
    </div>
    <div
      v-else
      class="choices"
      :class="{ pairs: choices.length === 4 || choices.length === 2, five: choices.length === 5 }"
      role="group"
      :aria-label="section + ' tasks'"
    >
      <button
        v-for="item in choices"
        :key="item.id"
        type="button"
        class="choice"
        :data-testid="item.testId ?? 'sc-task-' + item.id"
        :aria-label="item.title"
        :aria-description="item.hint"
        :disabled="disabled || item.disabled"
        @click="emit('update:modelValue', item.id)"
      >
        <CareIcon class="tile" :name="pictures[item.id] ?? 'folder'" />
        <span class="words"
          ><span class="label-text">{{ item.title }}</span
          ><span class="description">{{ item.hint }}</span></span
        >
        <AppIcon name="chevron" :size="17" class="next" />
      </button>
    </div>
  </div>
</template>
<style scoped>
.tasks {
  min-width: 0;
}
.choices {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 14px;
}
.choices.pairs {
  grid-template-columns: repeat(2, minmax(0, 1fr));
}
.choices.five {
  grid-template-columns: repeat(6, minmax(0, 1fr));
}
.five .choice {
  grid-column: span 2;
}
.five .choice:nth-child(n + 4) {
  grid-column: span 3;
}
.choice {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto;
  align-items: center;
  text-align: left;
  min-height: 104px;
  gap: 14px;
  padding: clamp(14px, 1.65cqw, 22px);
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  box-shadow: var(--shadow-1);
  color: var(--ink);
  transition:
    background var(--fast),
    border-color var(--fast);
}
.choice:hover:enabled {
  border-color: color-mix(in srgb, var(--action) 55%, var(--line));
  background: color-mix(in srgb, var(--tint) 32%, var(--panel));
}
.choice:hover:enabled .next {
  color: var(--action);
}
.tile {
  width: clamp(38px, 4.2cqw, 58px);
}
.next,
.divider,
.description {
  color: var(--muted);
}
.words {
  display: grid;
  gap: 5px;
}
.label-text {
  font: 500 clamp(15px, 1.5cqw, 18px)/1.25 var(--display);
  letter-spacing: -0.02em;
}
.description {
  font-size: 13px;
  line-height: 1.42;
  font-weight: 400;
  text-wrap: pretty;
}
.trail {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}
.trail .btn {
  font-weight: 450;
  background: var(--panel);
  border: 1px solid var(--line);
  padding-left: 7px;
  gap: 4px;
}
.trail .btn:hover:enabled {
  background: var(--tint);
}
.detail-icon {
  width: 1.35em;
}
.trail h2 {
  display: flex;
  gap: 0.35em;
  align-items: center;
  flex: 1;
  min-width: min(160px, 100%);
  font: 500 clamp(19px, 2.1cqw, 25px)/1.22 var(--display);
  letter-spacing: -0.025em;
  outline: none;
}
@container (max-width: 1000px) {
  .choices {
    gap: 10px;
  }
  .choice {
    min-height: 90px;
    gap: 10px;
    padding: 14px;
  }
  .tile {
    width: 42px;
    height: 42px;
    border-radius: 13px;
  }
}
@container (max-width:800px) {
  .choices,
  .choices.five {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .five .choice,
  .five .choice:nth-child(n + 4) {
    grid-column: auto;
  }
  .choices .choice:last-child:nth-child(odd) {
    grid-column: 1/-1;
  }
}
@container (max-width:550px) {
  .choices,
  .choices.pairs,
  .choices.five {
    grid-template-columns: minmax(0, 1fr);
  }
  .trail {
    gap: 6px;
  }
  .trail h2 {
    min-width: 110px;
  }
}
@media (min-height: 900px) {
  @container (min-width:1500px) {
    .choices {
      gap: 16px;
    }
    .choice {
      min-height: 138px;
      padding: 26px;
      gap: 20px;
    }
    .tile {
      width: 58px;
      height: 58px;
      border-radius: 18px;
    }
    .label-text {
      font-size: 20px;
    }
    .description {
      font-size: 14.5px;
    }
  }
}
@media (max-height: 740px) {
  @container (min-width:890px) {
    .choices {
      gap: 9px;
    }
    .choice {
      padding: 10px 12px;
      gap: 9px;
      min-height: 79px;
    }
    .words {
      gap: 2px;
    }
    .description {
      font-size: 12px;
      line-height: 1.32;
    }
    .label-text {
      font-size: 14px;
    }
    .tile {
      width: 37px;
      height: 37px;
    }
  }
}
</style>
