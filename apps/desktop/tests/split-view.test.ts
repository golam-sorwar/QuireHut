import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { defineComponent, h, nextTick, ref, type Component } from 'vue';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import App from '@/App.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import WorkGrid from '@/components/grid/WorkGrid.vue';
import WordReview from '@/words/WordReview.vue';
import WorkbookScreen from '@/spreadsheet/WorkbookScreen.vue';
import { sheetView } from '@/spreadsheet/view';
import { book, sheet as sample } from './workspace-examples';
import { mac, useShortcuts } from '@/lib/shortcuts';
import { activeId, closeTab, notices, tabs } from '@/lib/store';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const commands: string[] = [];
const compact = Object.assign(new EventTarget(), { matches: false });
const Studio = defineComponent({
  props: { id: { type: String, required: true } },
  setup(props) {
    const dialog = ref(false);
    useShortcuts({
      save: () => commands.push('save ' + props.id),
      find: () => commands.push('find ' + props.id),
      undo: () => commands.push('undo ' + props.id),
    });
    return () =>
      h('section', { id: props.id }, [
        h('h2', props.id),
        h('input'),
        h('button', { onClick: () => (dialog.value = true) }, 'Ask'),
        h(WorkGrid, { rows: 2, columns: 2, cell: () => '' }),
        dialog.value && h(ModalDialog, { title: 'Continue?', onClose: () => (dialog.value = false) }),
      ]);
  },
});
enableAutoUnmount(afterEach);
beforeEach(() => {
  compact.matches = false;
  vi.spyOn(window, 'matchMedia').mockReturnValue(compact as MediaQueryList);
  for (const id of ['sheet', 'doc', 'other'])
    tabs.push({
      id,
      title: id === 'sheet' ? 'Orders' : 'Letter',
      kind: 'tool',
      tool: id === 'sheet' ? 'data-studio' : 'document-studio',
      files: [],
    });
  activeId.value = 'sheet';
});
afterEach(() => {
  vi.restoreAllMocks();
  call.mockReset();
  commands.length = 0;
  activeId.value = 'home';
  tabs.splice(1);
  document.body.replaceChildren();
});

function shell(documentStudio: Component = Studio, spreadsheetStudio: Component = Studio) {
  return mount(App, {
    attachTo: document.body,
    global: {
      stubs: {
        SpreadsheetStudio: spreadsheetStudio,
        DocumentStudio: documentStudio,
        ReminderClock: true,
        AmbientBackdrop: true,
        DevToolsView: true,
        HomeView: true,
      },
    },
  });
}
async function choose(label: string) {
  document.querySelector<HTMLButtonElement>('nav.tabs [aria-label="All tabs"]')!.click();
  await flushPromises();
  const button = document.querySelector<HTMLButtonElement>(`.drop-panel button[aria-label="${label}"]`);
  expect(button, label).not.toBeNull();
  button!.click();
  await flushPromises();
}
function press(key: string) {
  document.activeElement!.dispatchEvent(
    new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key, ctrlKey: !mac, metaKey: mac }),
  );
}

it('routes keyboard, pointer and context commands to just one pane and keeps both drafts mounted', async () => {
  const w = shell();
  await choose('Show beside Letter, 2 of 2');
  const sheet = w.get<HTMLInputElement>('#sheet input').element;
  const letter = w.get<HTMLInputElement>('#other input').element;
  sheet.value = 'New cell';
  letter.value = 'New sentence';
  expect(w.findAll('.host[role=region]')).toHaveLength(2);
  expect(w.get('#doc').isVisible()).toBe(false);
  expect(w.get('.pane-active').text()).toContain('Orders');
  letter.focus();
  press('s');
  press('z');
  await flushPromises();
  expect(activeId.value).toBe('other');
  expect(document.activeElement).toBe(letter);
  expect(w.get('.pane-active').text()).toContain('Letter, 2 of 2');
  await w.get('#sheet h2').trigger('pointerdown');
  expect(activeId.value).toBe('sheet');
  press('f');
  await w.get('#other [role=gridcell]').trigger('contextmenu');
  await flushPromises();
  expect(activeId.value).toBe('other');
  expect(document.activeElement?.getAttribute('aria-label')).toBe('Copy');
  document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Escape' }));
  expect(document.activeElement).toBe(w.get('#other [role=grid]').element);
  press('z');
  expect(commands).toEqual(['save other', 'find sheet', 'undo other']);
  // Some web views don't focus a button that was activated by pointer.
  letter.focus();
  await w.get('.tab button[title="Orders"]').trigger('click');
  await flushPromises();
  expect(document.activeElement).toBe(w.get('.tab.on button').element);
  expect(activeId.value).toBe('sheet');
  letter.focus();
  await flushPromises();
  await choose('End split view');
  expect(w.get('#sheet').isVisible()).toBe(false);
  expect(w.get('#other').isVisible()).toBe(true);
  expect(w.get('#other input').element).toBe(letter);
  expect(letter.value).toBe('New sentence');
  expect(sheet.value).toBe('New cell');
});

it('suspends the exact pair for dialogs, narrow windows and unrelated tabs, and forgets it on close', async () => {
  tabs.push({ id: 'api', title: 'API Studio', kind: 'tool', tool: 'developer-tools', files: [] });
  const w = shell();
  await choose('Show beside Letter, 1 of 2');
  const input = w.get<HTMLInputElement>('#doc input').element;
  input.value = 'Pending';
  await w.get('#sheet button').trigger('click');
  await flushPromises();
  expect(w.get('#doc').isVisible()).toBe(false);
  press('s');
  expect(commands).toEqual([]);
  await w.get('[role=dialog]').trigger('keydown', { key: 'Escape' });
  await flushPromises();
  expect(w.get('#doc').isVisible()).toBe(true);
  compact.matches = true;
  compact.dispatchEvent(new Event('change'));
  await nextTick();
  expect(w.get('#doc').isVisible()).toBe(false);
  await w.get('.tab button[title="Letter"]').trigger('click');
  expect(w.get('#sheet').isVisible()).toBe(false);
  compact.matches = false;
  compact.dispatchEvent(new Event('change'));
  await flushPromises();
  expect(w.get('#sheet').isVisible()).toBe(true);
  expect(w.get('#doc input').element).toBe(input);
  expect(input.value).toBe('Pending');
  await w.get('.tab button[title="API Studio"]').trigger('click');
  expect(w.findAll('.host[role=region]')).toHaveLength(0);
  await w.get('.tabs .drop').trigger('click');
  await flushPromises();
  expect(document.querySelector('.drop-panel')?.textContent).not.toContain('Show beside');
  await w.get('.tabs .drop').trigger('click');
  activeId.value = 'sheet';
  await flushPromises();
  expect(w.get('#doc').isVisible()).toBe(true);
  closeTab('doc');
  await nextTick();
  expect(w.findAll('.host[role=region]')).toHaveLength(0);
  expect(w.get('#other').isVisible()).toBe(false);
});

it('says why two tabs cannot share the window and leaves them in one pane', async () => {
  tabs.push({ id: 'api', title: 'API Studio', kind: 'tool', tool: 'developer-tools', files: [] });
  const w = shell();
  const why = async (from: string, to: string) => {
    notices.splice(0);
    await w.get(`.tab button[title="${from}"]`).trigger('contextmenu');
    await flushPromises();
    document.querySelector<HTMLButtonElement>('.context-menu [aria-label="Can’t be side by side"]')!.click();
    await flushPromises();
    const entry = document.querySelector<HTMLButtonElement>(`.context-menu .side [aria-label="${to}"]`)!;
    const short = document.getElementById(entry.getAttribute('aria-describedby')!)!.textContent;
    entry.click();
    await flushPromises();
    expect(w.findAll('.host[role=region]')).toHaveLength(0);
    return [short, notices.at(-1)?.text];
  };
  expect(await why('Orders', 'API Studio')).toEqual([
    'It needs the whole window',
    'API Studio needs the whole window. A document from Document Studio and a spreadsheet can be side by side.',
  ]);
  expect((await why('Letter', 'Letter, 2 of 2'))[0]).toBe('Both are documents');
  await choose('Show beside Letter, 1 of 2');
  expect(w.findAll('.host[role=region]')).toHaveLength(2);
  compact.matches = true;
  compact.dispatchEvent(new Event('change'));
  await nextTick();
  expect((await why('Orders', 'Letter, 1 of 2'))[0]).toBe('Back when the window is wider');
  expect((await why('Orders', 'Letter, 2 of 2'))[0]).toBe('The window is too narrow');
  compact.matches = false;
  compact.dispatchEvent(new Event('change'));
  await flushPromises();
  expect(w.findAll('.host[role=region]')).toHaveLength(2);
  notices.splice(0);
});

it('offers the actions of a tab on the tab itself, with a picture and the shortcut of each', async () => {
  const w = shell();
  const tab = w.get<HTMLButtonElement>('.tab button[title="Orders"]');
  tab.element.focus();
  await tab.trigger('keydown', { key: 'F10', shiftKey: true });
  await flushPromises();
  const entries = [...document.querySelectorAll('.context-menu .entries > button')];
  expect(entries.map((e) => e.getAttribute('aria-label'))).toEqual([
    'Move tab left',
    'Move tab right',
    'Show beside Letter, 1 of 2',
    'Show beside Letter, 2 of 2',
    'Close tab',
  ]);
  expect(entries.every((e) => e.querySelector('.mark svg'))).toBe(true);
  expect(entries.at(-1)!.querySelector('kbd')?.textContent).toBe(mac ? '⌘W' : 'Ctrl+W');
  expect(document.activeElement).toBe(entries[1]);
  (entries[1] as HTMLButtonElement).click();
  await flushPromises();
  expect(tabs.slice(1).map((t) => t.id)).toEqual(['doc', 'sheet', 'other']);
});

it('keeps a late document read and grid focus from taking back command ownership', async () => {
  closeTab('other');
  let finish!: () => void;
  const read = new Promise((resolve) => {
    finish = () => resolve({ revision: '1', comments: true, blocks: [{ text: 'Letter', locked: false }] });
  });
  call.mockImplementation(async (op, args) => (op === 'runTool' && args.kind === 'words.read' ? read : null));
  const w = shell(WordReview);
  await choose('Show beside Letter');
  const sheet = w.get<HTMLInputElement>('#sheet input').element;
  sheet.focus();
  finish();
  await flushPromises();
  const paragraph = w.get<HTMLElement>('[aria-label="Paragraph 1"]').element;
  expect(document.activeElement).toBe(sheet);
  expect(activeId.value).toBe('sheet');
  press('s');
  expect(commands).toEqual(['save sheet']);
  paragraph.focus();
  await nextTick();
  w.getComponent(WorkGrid).vm.focus();
  expect(document.activeElement).toBe(paragraph);
  expect(activeId.value).toBe('doc');
});

it('keeps the in-progress cell when the document takes focus before the formula line is ready', async () => {
  closeTab('other');
  const file = { handle: 'file', revision: 'one', name: book.name, bytes: 1024, info: null, error: null };
  const view = sheetView('sheet', file, book, book.sheets[0]!, sample);
  call.mockImplementation(async (op, args) =>
    op === 'runTool' && args.kind === 'words.read'
      ? { revision: '1', comments: true, blocks: [{ text: 'Letter', locked: false }] }
      : null,
  );
  const w = shell(WordReview, defineComponent({ inheritAttrs: false, setup: () => () => h(WorkbookScreen, { view }) }));
  await choose('Show beside Letter');
  const paragraph = w.get<HTMLElement>('[aria-label="Paragraph 1"]').element;
  const grid = w.get<HTMLElement>('[role=grid]');
  grid.element.focus();
  await grid.trigger('keydown', { key: 'ArrowDown' });
  const typing = grid.trigger('keydown', { key: '7' });
  paragraph.focus();
  await typing;
  await flushPromises();
  const line = w.get<HTMLTextAreaElement>('textarea[aria-label="Value or formula"]').element;
  expect(line.value).toBe('7');
  expect(activeId.value).toBe('doc');
  expect(document.activeElement).toBe(paragraph);
  line.focus();
  expect(activeId.value).toBe('sheet');
  expect(line.value).toBe('7');
});
