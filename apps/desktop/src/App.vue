<script setup lang="ts">
import { apiFrame } from '@/components/devtools/api/frame';
import BackToSource from '@/components/work/BackToSource.vue';
import ContextMenu from '@/components/work/ContextMenu.vue';
import DropMenu from '@/components/work/DropMenu.vue';
import type { MenuEntry, WorkAction } from '@/components/work/action';
import ReminderClock from '@/notes/reminders/ReminderClock.vue';
import { computed, defineAsyncComponent, nextTick, onMounted, onUnmounted, ref, useTemplateRef, watch } from 'vue';
import { batchPane, history, openTool, showRunning, working as busy } from '@/lib/store';
import AmbientBackdrop from '@/components/AmbientBackdrop.vue';
import AppIcon from '@/components/AppIcon.vue';
import AuthorCredit from '@/components/AuthorCredit.vue';
import BrandMark from '@/components/BrandMark.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import PasswordDialog from '@/components/PasswordDialog.vue';
import type { IconName } from '@/lib/icons';
import { updates, openUpdates } from '@/lib/updates';
import { native, onCaptureAction, onCardAction, onOverlayRefused, windowDo } from '@/lib/bridge';
import { dispatchCaptureAction, overlayProblem } from '@/lib/capture';
import WelcomeDialog from '@/components/WelcomeDialog.vue';
import { carried, editors, send } from '@/lib/carry';
import { combo, hint, label, modals, useShortcuts } from '@/lib/shortcuts';
import {
  active,
  activeId,
  notify,
  closeTab,
  confirmLeave,
  modeSetters,
  closing,
  several,
  dismiss,
  hasUnsaved,
  isRunning,
  leaving,
  locked,
  opening,
  notices,
  palette,
  pickAndOpen,
  savers,
  saveSettings,
  settings,
  show,
  tabs,
  welcome,
  type Tab,
} from '@/lib/store';
import { toolById } from '@/lib/tools';
import HomeView from '@/views/HomeView.vue';
import TabHost from '@/views/TabHost.vue';
// The search field must be ready for the first keystroke after the shortcut.
import CommandPalette from '@/components/CommandPalette.vue';

const HistoryView = defineAsyncComponent(() => import('@/views/HistoryView.vue'));
const SettingsView = defineAsyncComponent(() => import('@/views/SettingsView.vue'));
const ToolsView = defineAsyncComponent(() => import('@/views/ToolsView.vue'));

/** The pieces of the logo: both sides of the roof, the wall and the foot. Places and pinned tools take them in turn. */
const pieces = ['roof', 'eave', 'wall', 'foot'] as const;
const nav: { id: 'home' | 'tools' | 'history'; label: string; icon: IconName }[] = [
  { id: 'home', label: 'Home', icon: 'home' },
  { id: 'tools', label: 'All tools', icon: 'apps' },
  { id: 'history', label: 'History', icon: 'history' },
];
const pins = computed(() =>
  settings.pins.flatMap((id) => {
    const tool = toolById(id);
    return tool ? [tool] : [];
  }),
);
const narrow = ref(false),
  inCare = computed(() => active.value.kind === 'tool' && active.value.tool === 'system-care'),
  inStudio = computed(
    () =>
      !!apiFrame.value ||
      (active.value.kind === 'document' && ['pdf', 'image'].includes(active.value.session.info.type)) ||
      (active.value.kind === 'tool' &&
        ['pdf-studio', 'document-studio', 'data-studio', 'notes', 'capture', 'convert-video', 'convert-audio'].includes(
          active.value.tool,
        )),
  ),
  collapsed = computed(() => inStudio.value || inCare.value || settings.sidebarCollapsed || narrow.value),
  showAmbient = computed(() => {
    const cur = active.value;
    if (cur.kind === 'home') return true;
    if (cur.kind === 'history') return history.value.length === 0;
    if (cur.kind === 'tool') {
      const dense = [
        'pdf-studio',
        'developer-tools',
        'data-studio',
        'document-studio',
        'notes',
        'system-care',
        'files',
        'capture',
        'markdown-studio',
      ];
      return !cur.files.length && !dense.includes(cur.tool);
    }
    return false;
  });
const query = matchMedia('(max-width: 1100px)'),
  single = matchMedia('(max-width: 1199px)'),
  compact = ref(single.matches),
  measure = () => {
    narrow.value = query.matches;
    compact.value = single.matches;
  };
const files = computed(() => tabs.filter((t) => t.kind === 'document' || t.kind === 'tool'));
type Work = (typeof files.value)[number];
// A third tab, a dialog or a narrow window only suspends the pair. Closing either member ends it.
const pair = ref<[string, string]>();
watch(files, (open) => {
  if (pair.value?.some((id) => !open.some((t) => t.id === id))) pair.value = undefined;
});
const split = computed(() => (!compact.value && !modals.open && pair.value?.includes(activeId.value) ? pair.value : undefined));
const ordinals = computed(() => {
  const groups = new Map<string, string[]>();
  for (const t of files.value) {
    const ids = groups.get(t.title);
    if (ids) ids.push(t.id);
    else groups.set(t.title, [t.id]);
  }
  const labels = new Map<string, string>();
  for (const ids of groups.values())
    if (ids.length > 1) ids.forEach((id, i) => labels.set(id, ', ' + (i + 1) + ' of ' + ids.length));
  return labels;
});
const icon = (t: Tab): IconName =>
  t.kind === 'tool'
    ? (toolById(t.tool)?.icon ?? 'apps')
    : t.kind === 'document'
      ? t.session.info.type === 'pdf'
        ? 'page'
        : 'image'
      : 'home';
const kept = computed(() => tabs.filter((t) => t.kind === 'document' || t.kind === 'tool' || t.kind === 'batch'));
// Other files dropped on the window would otherwise replace the page.
const block = (e: DragEvent) => {
  e.preventDefault();
};
onMounted(() => {
  measure();
  query.addEventListener('change', measure);
  single.addEventListener('change', measure);
  window.addEventListener('dragover', block);
  window.addEventListener('drop', block);
});
onUnmounted(() => {
  query.removeEventListener('change', measure);
  single.removeEventListener('change', measure);
  window.removeEventListener('dragover', block);
  window.removeEventListener('drop', block);
});
// A tab that was just opened may lie past the edge of the row.
const row = useTemplateRef<HTMLElement>('row');
const main = useTemplateRef<HTMLElement>('main');
let switched = '';
function switchWork(id: string) {
  if (id === activeId.value) return;
  switched = id;
  activeId.value = id;
}
const workButtons = () => row.value?.querySelectorAll<HTMLButtonElement>('.tab > button:first-child');
const moved = ref('');
function moveWork(index: number, by: number) {
  const from = files.value[index],
    to = files.value[index + by];
  if (!from || !to) return;
  // Swap only the two work slots. Home and other places stay in their original positions.
  const a = tabs.indexOf(from),
    b = tabs.indexOf(to);
  const start = Math.min(a, b),
    end = Math.max(a, b);
  const before = document.activeElement,
    current = activeId.value;
  tabs.splice(start, end - start + 1, tabs[end]!, ...tabs.slice(start + 1, end), tabs[start]!);
  moved.value = `${from.title} moved to ${index + by + 1} of ${files.value.length}`;
  void nextTick(() => {
    if (
      modals.open ||
      current !== activeId.value ||
      (document.activeElement !== before && document.activeElement !== document.body)
    )
      return;
    const button = workButtons()?.[files.value.indexOf(from)];
    button?.focus();
    button?.parentElement?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
  });
}
function workKey(e: KeyboardEvent, index: number) {
  if (e.defaultPrevented || e.isComposing || e.altKey || modals.open) return;
  // Not every web view turns these keys into a request for the menu.
  if (e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey)) return tabContext(e, files.value[index]!);
  const by = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
  if (e.ctrlKey || e.metaKey || e.shiftKey) {
    if (!by || !e.shiftKey || e.ctrlKey === e.metaKey) return;
    e.preventDefault();
    moveWork(index, by);
    return;
  }
  const count = files.value.length;
  const next = by ? (index + by + count) % count : { Home: 0, End: count - 1 }[e.key];
  if (next === undefined) return;
  e.preventDefault();
  workButtons()?.[next]?.focus();
}
const tabMenu = computed(() => {
  const items: (MenuEntry & { key?: string })[] = files.value.map((t, index) => ({
    key: t.id,
    label:
      t.title + (ordinals.value.get(t.id) ?? '') + (hasUnsaved(t) ? ', unsaved changes' : '') + (isRunning(t) ? ', working' : ''),
    icon: icon(t),
    checked: t.id === activeId.value,
    run: () => {
      switchWork(t.id);
      workButtons()?.[index]?.focus();
    },
  }));
  const current = files.value.find((t) => t.id === activeId.value);
  return current ? [...items, ...tabActions(current)] : items;
});
const pairKind = (t: Tab) =>
  t.kind === 'tool' ? { 'data-studio': 'spreadsheet', 'document-studio': 'document' }[t.tool] : undefined;
/** Why two tabs can't share the window: a few words for the menu, and what to do instead. Undefined when they can. */
function refusal(a: Tab, b: Tab): { short: string; next: string } | undefined {
  const [one, other] = [pairKind(a), pairKind(b)];
  if (!one || !other)
    return {
      short: `${one ? 'It needs' : 'This tab needs'} the whole window`,
      next: `${(one ? b : a).title} needs the whole window. A document from Document Studio and a spreadsheet can be side by side.`,
    };
  if (one === other)
    return {
      short: `Both are ${one}s`,
      next: 'One document and one spreadsheet can be side by side. Two of the same kind take turns.',
    };
  if (!compact.value) return;
  return pair.value?.includes(a.id) && pair.value.includes(b.id)
    ? {
        short: 'Back when the window is wider',
        next: 'Both tabs are still open. Make the window wider to see them together again.',
      }
    : { short: 'The window is too narrow', next: 'Make the window wider, then choose this again.' };
}
/** What can be done with a tab, for the list of tabs and for the menu on the tab itself. */
function tabActions(t: Work): (MenuEntry & { key?: string })[] {
  const index = files.value.indexOf(t);
  const items: (MenuEntry & { key?: string })[] = [
    {
      label: 'Move tab left',
      icon: 'left',
      keys: label('Mod+Shift+←'),
      divide: true,
      disabled: index === 0,
      run: () => moveWork(index, -1),
    },
    {
      label: 'Move tab right',
      icon: 'chevron',
      keys: label('Mod+Shift+→'),
      disabled: index === files.value.length - 1,
      run: () => moveWork(index, 1),
    },
  ];
  const paired = !!pair.value?.includes(t.id);
  if (paired) items.push({ label: 'End split view', icon: 'compare', divide: true, run: () => (pair.value = undefined) });
  const refused: (WorkAction & { path: string })[] = [];
  let first = !paired;
  for (const other of files.value) {
    if (other.id === t.id || (split.value?.includes(t.id) && split.value.includes(other.id))) continue;
    const name = other.title + (ordinals.value.get(other.id) ?? '');
    const why = refusal(t, other);
    if (why) {
      refused.push({
        label: name,
        icon: icon(other),
        path: why.short,
        run: () => notify('These tabs stay in one pane', why.next),
      });
      continue;
    }
    items.push({
      key: 'beside:' + other.id,
      label: `Show beside ${name}`,
      icon: 'compare',
      divide: first,
      run: () => {
        if (modals.open || !files.value.includes(t) || !files.value.includes(other)) return;
        pair.value = [t.id, other.id];
        switchWork(t.id);
      },
    });
    first = false;
  }
  if (refused.length) items.push({ label: 'Can’t be side by side', icon: 'info', divide: first, items: refused });
  items.push({
    label: 'Close tab',
    icon: 'close',
    keys: t.id === activeId.value ? label(combo('close')) : undefined,
    divide: true,
    run: () => closeWork(t.id),
  });
  return items;
}
const context = useTemplateRef<InstanceType<typeof ContextMenu>>('context');
function tabContext(event: MouseEvent | KeyboardEvent, t: Work) {
  if (modals.open) return;
  const go: WorkAction = { label: 'Switch to this tab', icon: icon(t), run: () => switchWork(t.id) };
  const own = tabActions(t);
  void context.value?.show(event, t.id === activeId.value ? own : [go, ...own]);
}
function focusDestination() {
  const container = main.value?.querySelector<HTMLElement>('.pane-active') ?? main.value;
  if (!container) return;
  const heading = [...container.querySelectorAll<HTMLElement>('h1, h2')].find((el) => {
    if (el.closest('[hidden], [inert], [aria-hidden="true"]')) return false;
    let cur: HTMLElement | null = el;
    while (cur && cur !== container) {
      if (cur.style.display === 'none') return false;
      cur = cur.parentElement;
    }
    return true;
  });
  if (heading) {
    if (!heading.hasAttribute('tabindex')) heading.tabIndex = -1;
    heading.focus({ preventScroll: true });
    return;
  }
  container.focus({ preventScroll: true });
}
function focusIfMain() {
  if (document.activeElement === main.value) focusDestination();
}
watch(activeId, async (id) => {
  const stay = switched === id || target.value === id;
  switched = '';
  const before = document.activeElement;
  await nextTick();
  if (id !== activeId.value) return;
  row.value?.querySelector('.tab.on')?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
  if (modals.open || !main.value) return;
  const now = document.activeElement;
  if (stay && now?.closest('.host.pane:not(.pane-active)'))
    row.value?.querySelector<HTMLButtonElement>('.tab.on button')?.focus();
  else if (!stay && (now === document.body || now === before)) focusDestination();
});
function closeWork(id: string, confirmed = false) {
  const index = files.value.findIndex((t) => t.id === id);
  closeTab(id, confirmed);
  if (index < 0 || files.value.some((t) => t.id === id)) return;
  const activeAfter = activeId.value;
  void nextTick(() => {
    if (modals.open || activeId.value !== activeAfter) return;
    const buttons = workButtons();
    const targetButton = buttons?.[index] ?? buttons?.[index - 1];
    if (targetButton) targetButton.focus();
    else focusDestination();
  });
}
const reading = computed(() => {
  const [first, ...rest] = [...opening.values()];
  return first === undefined ? '' : rest.length ? `${first} and ${rest.length} more` : first;
});
// Pages dragged from one PDF onto the tab of another: dropping copies them, waiting opens that tab.
const target = ref('');
let wait = 0;
function hover(e: DragEvent, t: Tab) {
  const to = editors.get(t.id);
  if (!carried.value || !to || to.id === carried.value.from.id) return;
  if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy';
  if (target.value === t.id) return;
  away();
  target.value = t.id;
  wait = window.setTimeout(() => {
    activeId.value = t.id;
    const set = modeSetters.get(t.id);
    if (set) void set('pages');
    else to.mode.value = 'pages';
  }, 900);
}
function away() {
  clearTimeout(wait);
  target.value = '';
}
async function drop(t: Tab) {
  const c = carried.value,
    to = editors.get(t.id);
  away();
  carried.value = null;
  if (c && to) await send(c.from, to, c.pages);
}
async function saveAndClose(id: string) {
  closing.value = null;
  if (await savers.get(id)?.()) {
    if (activeId.value === id) closeWork(id);
    else closeTab(id);
  }
}
function runCaptureAction(action: string) {
  if (!dispatchCaptureAction(action)) {
    const mode =
      action === 'start-recording' ||
      action === 'toggle-recording' ||
      action === 'pause' ||
      action === 'resume' ||
      action === 'toggle-pause'
        ? 'record'
        : 'screenshot';
    openTool('capture', [], { mode });
  }
}
let stopCaptureEvents: (() => void) | undefined;
onMounted(() => {
  if (native) {
    const listening = Promise.all([
      onCaptureAction(runCaptureAction),
      onCardAction((action, take) => runCaptureAction(`take:${action}:${take}`)),
      onOverlayRefused((reason) => {
        if (reason === 'not-kept') return notify('Picture not kept', 'The picture could not be written. Take it again.', 'error');
        const said = overlayProblem(reason);
        if (said) notify('Using the system picker', said);
      }),
    ]);
    stopCaptureEvents = () => void listening.then((all) => all.forEach((stop) => stop()));
  }
});
onUnmounted(() => {
  stopCaptureEvents?.();
});
useShortcuts({
  open: () => void pickAndOpen(),
  palette: () => {
    palette.value = true;
  },
  close: () => closeWork(activeId.value),
  settings: () => show('settings'),
  jobs: () => showRunning(),
  'capture-shot': () => runCaptureAction('take-screenshot'),
  'capture-area': () => runCaptureAction('capture-area'),
  'capture-record': () => runCaptureAction('toggle-recording'),
  'capture-pause': () => runCaptureAction('toggle-pause'),
  'capture-mute': () => runCaptureAction('toggle-mic'),
});
// The entry for running work comes and goes. While it has the focus it stays, or the focus would be lost.
const held = ref(false);
function hold(e: FocusEvent) {
  // The window can lose the focus too. The entry gets it back with the window.
  held.value = document.activeElement === e.currentTarget;
}
const listed = computed(() => active.value.kind === 'batch' && batchPane.value === 'running');
const pinOpen = (id: string) =>
  id === 'batch' ? active.value.kind === 'batch' && !listed.value : active.value.kind === 'tool' && active.value.tool === id;
</script>
<template>
  <div class="app" :class="{ collapsed }">
    <ReminderClock />
    <a class="skip" href="#main">Skip to content</a>
    <nav class="side" aria-label="Main">
      <div class="brand">
        <BrandMark :size="28" /><span v-if="!collapsed">Quire<b>Hut</b></span>
        <button
          v-if="!narrow && !inCare && !inStudio"
          type="button"
          class="toggle"
          :aria-label="collapsed ? 'Expand the sidebar' : 'Collapse the sidebar'"
          :title="collapsed ? 'Expand the sidebar' : 'Collapse the sidebar'"
          @click="saveSettings({ sidebarCollapsed: !settings.sidebarCollapsed })"
        >
          <AppIcon name="sidebar" :size="18" />
        </button>
      </div>
      <div class="places scroll">
        <ul>
          <li v-for="(n, i) in nav" :key="n.id">
            <button
              type="button"
              :class="[pieces[i], { on: activeId === n.id }]"
              :aria-current="activeId === n.id ? 'page' : undefined"
              :title="collapsed ? n.label : undefined"
              :aria-label="n.label"
              @click="show(n.id)"
            >
              <i class="tile"><AppIcon :name="n.icon" :size="17" /></i><span v-if="!collapsed">{{ n.label }}</span>
            </button>
          </li>
        </ul>
        <p v-if="pins.length" id="pinned" class="group" :class="{ sr: collapsed }">Pinned</p>
        <ul v-if="pins.length" aria-labelledby="pinned" :class="{ ruled: collapsed }">
          <li v-for="(tool, i) in pins" :key="tool.id">
            <button
              type="button"
              :class="[pieces[i % pieces.length], { on: pinOpen(tool.id) }]"
              :aria-current="pinOpen(tool.id) ? 'page' : undefined"
              :aria-label="tool.name"
              :title="collapsed ? tool.name : undefined"
              @click="openTool(tool.id)"
            >
              <i class="tile"><AppIcon :name="tool.icon" :size="17" /></i><span v-if="!collapsed">{{ tool.name }}</span>
            </button>
          </li>
        </ul>
      </div>
      <ul class="low">
        <li v-if="busy || held" class="running">
          <button
            type="button"
            class="foot"
            :class="{ on: listed }"
            :aria-current="listed ? 'page' : undefined"
            :aria-label="busy ? `Running ${busy}` : 'Finished'"
            :title="hint('jobs')"
            @click="showRunning()"
            @focus="hold"
            @blur="hold"
          >
            <i class="tile"><AppIcon name="play" :size="17" /></i
            ><span v-if="!collapsed">{{ busy ? 'Running' : 'Finished' }}</span
            ><strong v-if="busy" class="count">{{ ` ${busy}` }}</strong>
          </button>
        </li>
        <li>
          <button
            type="button"
            :class="{ on: activeId === 'settings' }"
            :aria-current="activeId === 'settings' ? 'page' : undefined"
            :aria-label="updates.offer ? 'Settings, update available' : 'Settings'"
            :title="updates.offer ? 'Update available' : hint('settings')"
            @click="updates.offer ? openUpdates() : show('settings')"
          >
            <i class="tile"><AppIcon name="settings" :size="17" /></i><span v-if="!collapsed">Settings</span
            ><strong v-if="updates.offer" class="count" aria-hidden="true">1</strong>
          </button>
        </li>
      </ul>
      <footer><AuthorCredit :compact="collapsed" /></footer>
    </nav>
    <div class="main">
      <AmbientBackdrop v-if="showAmbient" />
      <nav v-if="files.length" ref="row" class="tabs" aria-label="Open work">
        <BackToSource />
        <DropMenu v-if="files.length > 1" label="All tabs" icon="chevron-down" plain :items="tabMenu" />
        <ContextMenu ref="context" label="Tab" />
        <span class="sr" role="status">{{ moved }}</span>
        <div class="tab-list scroll">
          <div
            v-for="(t, index) in files"
            :key="t.id"
            class="tab"
            :class="{ on: t.id === activeId, target: t.id === target }"
            @mousedown.middle.prevent="closeWork(t.id)"
            @dragover="hover($event, t)"
            @dragleave="away"
            @drop="drop(t)"
            @contextmenu="tabContext($event, t)"
          >
            <button
              type="button"
              :aria-current="t.id === activeId ? 'page' : undefined"
              :title="t.title"
              :aria-keyshortcuts="
                files.length > 1
                  ? 'Control+Shift+ArrowLeft Control+Shift+ArrowRight Meta+Shift+ArrowLeft Meta+Shift+ArrowRight'
                  : undefined
              "
              @keydown="workKey($event, index)"
              @click="switchWork(t.id)"
            >
              <span class="sr">Switch to </span><AppIcon :name="icon(t)" :size="16" /><span class="clip">{{ t.title }}</span
              ><span v-if="ordinals.has(t.id)" class="sr">{{ ordinals.get(t.id) }}</span
              ><i v-if="hasUnsaved(t)" class="dot" title="Unsaved changes"><span class="sr">, unsaved changes</span></i>
              <span v-if="isRunning(t)" title="Working"><AppIcon name="play" :size="14" /><span class="sr">, working</span></span>
            </button>
            <button
              type="button"
              class="x"
              :aria-label="`Close ${t.title}${ordinals.get(t.id) ?? ''}`"
              :title="`Close ${t.title}`"
              @click="closeWork(t.id)"
            >
              <AppIcon name="close" :size="14" />
            </button>
          </div>
        </div>
      </nav>
      <div role="status" aria-live="polite">
        <div v-if="reading && !locked" class="opening">
          <span class="clip">Opening {{ reading }}…</span>
          <div class="progress unknown"><i /></div>
        </div>
      </div>
      <main ref="main" id="main" tabindex="-1" :class="{ split: !!split }">
        <HomeView v-if="active.kind === 'home'" />
        <ToolsView v-else-if="active.kind === 'tools'" @vue:mounted="focusIfMain" />
        <HistoryView v-else-if="active.kind === 'history'" @vue:mounted="focusIfMain" />
        <SettingsView v-else-if="active.kind === 'settings'" @vue:mounted="focusIfMain" />
        <TabHost
          v-for="t in kept"
          v-show="t.id === activeId || split?.includes(t.id)"
          :key="t.id"
          :tab="t"
          :pane="split?.includes(t.id) ? t.title + (ordinals.get(t.id) ?? '') : undefined"
          @activate="switchWork(t.id)"
        />
      </main>
    </div>
    <TransitionGroup tag="div" name="fade" class="notices" role="status" aria-live="polite">
      <div v-for="n in notices" :key="n.id" class="notice" :class="n.tone">
        <AppIcon :name="n.tone === 'error' ? 'warning' : 'check'" :size="18" />
        <div class="grow">
          <strong>{{ n.title }}</strong>
          <p v-if="n.text">{{ n.text }}</p>
          <button
            v-if="n.action"
            type="button"
            class="link"
            @click="
              n.action.run();
              dismiss(n.id);
            "
          >
            {{ n.action.label }}
          </button>
        </div>
        <button type="button" class="x" aria-label="Dismiss" title="Dismiss" @click="dismiss(n.id)">
          <AppIcon name="close" :size="15" />
        </button>
      </div>
    </TransitionGroup>
    <CommandPalette v-if="palette" />
    <PasswordDialog />
    <WelcomeDialog v-if="welcome" @close="welcome = false" />
    <ModalDialog
      v-if="leaving"
      :title="leaving.unsaved.length ? 'Close without saving?' : 'Stop working files?'"
      @close="leaving = null"
    >
      <p v-if="leaving.unsaved.length" class="muted">
        Closing QuireHut discards unsaved work in <strong>{{ leaving.unsaved.join(', ') }}</strong>.
      </p>
      <p v-if="leaving.working" class="muted">Files are still being processed. Finished results are kept, the rest will stop.</p>
      <div class="actions">
        <button type="button" class="btn danger" @click="confirmLeave">Close anyway</button
        ><button
          v-if="leaving.background"
          type="button"
          class="btn"
          @click="
            leaving = null;
            void windowDo('hide');
          "
        >
          Keep working in the background</button
        ><button type="button" class="btn primary" autofocus @click="leaving = null">Keep open</button>
      </div>
    </ModalDialog>
    <ModalDialog v-if="several" :title="'Open ' + several.count + ' files?'" @close="several.done('cancel')">
      <p>Open each file in its own tab, or use Batch to apply the same steps to the files.</p>
      <div class="actions">
        <button type="button" class="btn" @click="several.done('cancel')">Cancel</button>
        <button type="button" class="btn" @click="several.done('batch')">Use Batch</button>
        <button type="button" class="btn primary" autofocus @click="several.done('all')">Open all</button>
      </div>
    </ModalDialog>
    <ModalDialog
      v-if="closing"
      :title="isRunning(closing) ? 'Close while it is working?' : 'Close without saving?'"
      @close="closing = null"
    >
      <p v-if="isRunning(closing)" class="muted">
        <strong>{{ closing.title }}</strong> is still working. Closing the tab can stop it or lose its result.
      </p>
      <p v-else class="muted">
        Closing the tab discards unsaved work in <strong>{{ closing.title }}</strong>.
      </p>
      <div class="actions">
        <button
          type="button"
          class="btn danger"
          @click="
            closeWork(closing.id, true);
            closing = null;
          "
        >
          {{ isRunning(closing) ? 'Close anyway' : 'Discard' }}</button><button
          type="button"
          class="btn"
          :class="{ primary: !savers.has(closing.id) }"
          :autofocus="!savers.has(closing.id)"
          @click="closing = null"
        >
          Keep open</button
        ><button v-if="savers.has(closing.id)" type="button" class="btn primary" autofocus @click="saveAndClose(closing.id)">
          Save
        </button>
      </div>
    </ModalDialog>
  </div>
</template>
<style scoped>
.app {
  height: 100%;
  display: grid;
  grid-template-columns: 208px minmax(0, 1fr);
}
.app.collapsed {
  grid-template-columns: 60px minmax(0, 1fr);
}
/* Keep covered controls out of the tab order without moving the workspace. */
.app:has(.devtools-main.expanded) > .skip,
.app:has(.devtools-main.expanded) > .side,
.app:has(.devtools-main.expanded) > .main > .tabs {
  visibility: hidden;
}
.skip {
  position: absolute;
  left: 8px;
  top: -60px;
  z-index: 99;
  padding: 8px 14px;
  background: var(--raised);
  border-radius: var(--r);
  box-shadow: var(--shadow-2);
}
.skip:focus {
  top: 8px;
}
.side {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 14px 10px 8px;
  background: var(--panel);
  border-right: 1px solid var(--line);
  min-width: 0;
  min-height: 0;
}
/* Only the places scroll, so Settings and the credit stay reachable in a low window. */
.side > :not(.places) {
  flex: none;
}
.side .places {
  flex: 1 1 0;
  min-height: 40px;
  align-content: start;
  /* Room for the focus ring, which scrolling would cut off. */
  margin: -4px;
  padding: 4px;
}
.side footer {
  padding-top: 6px;
  margin-top: 2px;
  border-top: 1px solid var(--line);
}
@media (max-height: 420px) {
  .side .brand > :not(.toggle),
  .side .brand:not(:has(.toggle)) {
    display: none;
  }
}
.brand {
  display: flex;
  align-items: center;
  gap: 10px;
  height: 34px;
  padding: 0 6px;
  margin-bottom: 12px;
  font: 600 15px/1 var(--display);
  letter-spacing: -0.01em;
  white-space: nowrap;
}
.brand b {
  color: var(--action);
  font-weight: inherit;
}
.collapsed .brand {
  flex-direction: column;
  height: auto;
  padding: 3px 0 0;
}
.group {
  padding: 14px 10px 6px;
  color: var(--faint);
  font-size: 12px;
  font-weight: 600;
}
.ruled {
  margin-top: 8px;
  padding-top: 8px;
  border-top: 1px solid var(--line);
}
.side button {
  display: flex;
  align-items: center;
  position: relative;
  gap: 10px;
  width: 100%;
  height: 36px;
  padding: 0 7px;
  border-radius: var(--r);
  color: var(--muted);
  white-space: nowrap;
  transition:
    background var(--fast),
    color var(--fast);
}
.side button:hover {
  background: var(--sunken);
  color: var(--ink);
}
/* Mixed with the ink, a colour of the logo stays readable in light and in dark. */
.side button {
  --piece: var(--action);
  --on-piece: var(--on-action);
  --tone: color-mix(in srgb, var(--piece) 50%, var(--ink));
  --wash: color-mix(in srgb, color-mix(in srgb, var(--piece) 82%, var(--ink)) 16%, transparent);
}
.side .roof {
  --piece: var(--qh-forest);
  --on-piece: #ffffff;
  --corner: 11px 4px 4px 4px;
}
.side .eave {
  --piece: var(--qh-mint);
  --on-piece: var(--qh-slate);
  --corner: 4px 11px 4px 4px;
}
.side .wall {
  --piece: var(--qh-slate);
  --on-piece: #ffffff;
  --corner: 4px 4px 4px 11px;
}
.side .foot {
  --piece: var(--qh-amber);
  --on-piece: var(--qh-slate);
  --corner: 4px 4px 11px 4px;
}
.tile {
  flex: none;
  display: grid;
  place-items: center;
  width: 26px;
  height: 26px;
  border-radius: var(--corner, var(--r-s));
  transition:
    background var(--fast),
    color var(--fast);
}
:is(.roof, .eave, .wall, .foot) .tile {
  background: var(--wash);
  color: var(--tone);
}
.side button.on {
  background: var(--wash);
  color: var(--ink);
  font-weight: 600;
}
.side button.on .tile {
  background: var(--piece);
  color: var(--on-piece);
  /* Keeps the dark piece visible on a dark panel. */
  box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--tone) 45%, transparent);
}
:global(:root[data-theme='contrast'] .side button) {
  --piece: var(--action);
  --on-piece: var(--on-action);
  --tone: var(--ink);
}
.side button .count {
  margin-left: auto;
  min-width: 1.4em;
  padding: 0 6px;
  border-radius: 99px;
  background: var(--sunken);
  color: var(--ink);
  font-size: 12px;
  font-weight: 650;
  line-height: 18px;
  text-align: center;
}
/* The filled pane shows that the sidebar is open. */
.side .toggle {
  justify-content: center;
  width: 28px;
  height: 28px;
  margin-left: auto;
  padding: 0;
  --pane: color-mix(in srgb, var(--piece) 50%, transparent);
  background: linear-gradient(var(--pane), var(--pane)) 8.4px 9.1px / 3.7px 9.8px no-repeat;
}
.side .toggle:hover {
  background-color: var(--sunken);
}
.collapsed .side .toggle {
  margin: 0;
  background-image: none;
}
.app.collapsed .side button .count {
  position: absolute;
  top: 0;
  right: 0;
  padding: 0 4px;
  font-size: 11px;
  line-height: 15px;
}
.side ul {
  display: grid;
  gap: 2px;
}
.main {
  position: relative;
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
}
.main > .tabs,
.main > main {
  position: relative;
  z-index: 1;
}
main {
  flex: 1;
  min-height: 0;
}
main.split {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  grid-template-rows: minmax(0, 1fr);
  gap: 4px;
  background: var(--line);
}
main:focus-visible {
  outline: none;
}
main :is(h1, h2):focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: 4px;
  border-radius: var(--r-s);
}
.tab > button:first-child:focus-visible {
  outline-offset: -2px;
}
/* Work that is over at once would only make the menu flicker. */
.running {
  animation: appear 1ms linear 400ms backwards;
}
/* Shown only when reading takes long enough to be noticed. */
.opening {
  position: absolute;
  left: 50%;
  top: 46px;
  translate: -50% 0;
  z-index: 40;
  display: grid;
  gap: 8px;
  width: min(320px, calc(100% - 24px));
  padding: 10px 14px;
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  background: var(--raised);
  box-shadow: var(--shadow-2);
  animation: appear 1ms linear 250ms backwards;
}
@keyframes appear {
  from {
    visibility: hidden;
  }
}
.tabs {
  display: flex;
  gap: 2px;
  flex: none;
  padding: 6px 8px 0;
  background: var(--sunken);
  border-bottom: 1px solid var(--line);
}
.tab-list {
  display: flex;
  flex: 1;
  gap: 2px;
  min-width: 0;
  overflow-y: hidden;
}
.tabs :deep(.drop) {
  width: 34px;
  padding: 0;
  flex: none;
  align-self: flex-start;
}
.tab {
  display: flex;
  align-items: center;
  max-width: 230px;
  min-width: min(144px, 100%);
  height: 34px;
  padding-right: 5px;
  border-radius: 9px 9px 0 0;
  color: var(--muted);
}
.tab:hover {
  background: color-mix(in srgb, var(--panel) 55%, transparent);
}
.tab.target {
  box-shadow: inset 0 0 0 2px var(--focus);
}
.tab.on {
  background: var(--panel);
  color: var(--ink);
  box-shadow: 0 0 0 1px var(--line);
  clip-path: inset(-2px -2px 0 -2px);
}
.tab > button:first-child {
  display: flex;
  align-items: center;
  gap: 7px;
  flex: 1;
  min-width: 0;
  height: 100%;
  padding: 0 6px 0 11px;
  font-size: 13px;
}
.tab > button:first-child svg {
  flex: none;
}
.tab .x {
  width: 28px;
  height: 28px;
}
.x {
  display: grid;
  place-items: center;
  width: 24px;
  height: 24px;
  border-radius: 6px;
  flex: none;
  color: var(--muted);
}
.x:hover {
  background: var(--line);
  color: var(--ink);
}
.dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--action);
  flex: none;
}
.notices {
  position: fixed;
  left: 226px;
  bottom: 44px;
  z-index: 59;
  display: grid;
  gap: 8px;
  width: min(370px, calc(100vw - 36px));
}
.collapsed .notices {
  left: 78px;
}
.notice {
  display: flex;
  gap: 10px;
  padding: 12px 10px 12px 14px;
  border-radius: var(--r-l);
  background: var(--raised);
  border: 1px solid var(--line);
  box-shadow: var(--shadow-2);
}
.notice > svg {
  color: var(--action);
  flex: none;
  margin-top: 1px;
}
.notice.error > svg {
  color: var(--danger);
}
.notice p {
  color: var(--muted);
  font-size: 13px;
  overflow-wrap: anywhere;
}
.notice strong {
  overflow-wrap: anywhere;
}
.actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
</style>
