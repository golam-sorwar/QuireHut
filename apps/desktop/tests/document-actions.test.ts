import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { HistoryItem } from '@/bindings/HistoryItem';
import type { Session } from '@/bindings/Session';
import Organise from '@/documents/organise.vue';
import Export from '@/documents/export.vue';
import { tabs, settings, history, notices, jobs } from '@/lib/store';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const file: OpenedFile = { handle: 'recent', name: 'Letter.docx', revision: 'one', bytes: 240, info: null, error: null };
const item: HistoryItem = { name: file.name, id: 'recent', file, at: 1, folder: 'Documents', what: 'opened' };
const renamed = 'Monthly (2).docx';
const close: Array<() => void> = [];
beforeEach(() => {
  tabs.splice(1);
  settings.keepRecents = true;
  history.value = [item];
  call.mockReset().mockImplementation(async (name, p) => {
    if (name === 'previewRename') {
      const proposedName = p.rules[0].pairs['Letter.docx'];
      return [
        { proposedName, changed: true, error: proposedName === 'Monthly.docx' ? 'a file with this name already exists' : null },
      ];
    }
    if (name === 'officePreview') {
      if (p.ask.act === 'text') return 'job';
      if (p.ask.act === 'rename') return { handles: ['recent', 'open'], name: renamed };
      if (p.ask.act === 'duplicate') return { ...file, name: 'Copy.docx', handle: 'new' };
    }
    if (name === 'history') return [{ ...item, name: renamed, file: { ...file, name: renamed } }];
    if (name === 'revealFile') return null;
    if (name === 'pickSave') return { grant: 'save', name: p.name, folder: false };
    if (name === 'forgetJob') return null;
    if (name === 'snapshot')
      return { job: 'job', state: 'completed', items: [{ state: 'completed', outputs: [{ name: 'Letter.md', saved: true }] }] };
    throw Error('Unexpected request');
  });
});
afterEach(() => {
  close.splice(0).forEach((f) => f());
  history.value = [];
  notices.splice(0);
  tabs.splice(1);
  jobs.clear();
});
async function menu() {
  const ui = mount(Organise, { attachTo: document.body, props: { item } });
  close.push(() => ui.unmount());
  ui.get<HTMLButtonElement>('[aria-label="File actions for Letter.docx"]').element.focus();
  await ui.get('[aria-label="File actions for Letter.docx"]').trigger('click');
  return ui;
}
async function press(text: string) {
  const button = [...document.querySelectorAll('button')].find((el) => el.textContent?.trim() === text);
  expect(button, text).toBeTruthy();
  button!.click();
  await flushPromises();
}
it('offers a checked alternative and renames only tabs for that exact file', async () => {
  for (const id of ['open', 'different'])
    tabs.push({ id, kind: 'tool', title: file.name, tool: 'document-studio', files: [{ ...file, handle: id }] });
  await menu();
  await press('Rename');
  const input = document.querySelector<HTMLInputElement>('[aria-label="File name"]')!;
  input.value = 'Monthly';
  input.dispatchEvent(new Event('input', { bubbles: true }));
  await press('Rename');
  expect(document.body.textContent).toContain(renamed);
  expect(call.mock.calls.some(([name]) => name === 'officePreview')).toBe(false);
  await press('Use ' + renamed);
  await press('Rename');
  expect(call).toHaveBeenCalledWith('officePreview', { ask: { act: 'rename', handle: 'recent', name: renamed } });
  expect(tabs[1]).toMatchObject({ title: renamed, files: [{ handle: 'open', name: renamed }] });
  expect(tabs[2]?.title).toBe('Letter.docx');
  expect(history.value[0]?.name).toBe(renamed);
});
it('uses the original handle for a duplicate and for revealing its folder', async () => {
  const ui = await menu();
  await press('Make a copy');
  expect(call).toHaveBeenCalledWith('pickSave', { name: 'Letter-copy.docx' });
  expect(call).toHaveBeenCalledWith('officePreview', { ask: { act: 'duplicate', handle: 'recent', grant: 'save' } });
  await ui.get('[aria-label="File actions for Letter.docx"]').trigger('click');
  await press('Show in folder');
  expect(call).toHaveBeenCalledWith('revealFile', { handle: 'recent' });
});
it('returns focus on Escape and cancels without sending a rename', async () => {
  const ui = await menu();
  await press('Rename');
  document.querySelector('[role=dialog]')!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  await flushPromises();
  expect(document.querySelector('[role=dialog]')).toBeNull();
  expect(document.activeElement).toBe(ui.get('[aria-label="File actions for Letter.docx"]').element);
  expect(call).not.toHaveBeenCalled();
});
it.each([
  ['Plain text', 'txt'],
  ['Markdown', 'md'],
])('exports %s from the open preview with a protected source', async (button, ext) => {
  const tab = {
    id: 'a',
    kind: 'document' as const,
    mode: 'view',
    session: { session: 'preview' } as Session,
    title: file.name,
    file,
  };
  const ui = mount(Export, { attachTo: document.body, props: { tab } });
  close.push(() => ui.unmount());
  await press('Export text');
  await press(button);
  expect(call).toHaveBeenCalledWith('pickSave', { name: 'Letter.' + ext });
  expect(call).toHaveBeenCalledWith('officePreview', {
    ask: { act: 'text', session: 'preview', grant: 'save', markdown: ext === 'md' },
  });
  expect(call).toHaveBeenCalledWith('forgetJob', { job: 'job' });
});

it('suggests a different file name for an original plain text file and respects a cancelled picker', async () => {
  const source = { ...file, name: 'Report.txt' };
  const tab = {
    id: 'a',
    kind: 'document' as const,
    mode: 'view',
    session: { session: 'preview' } as Session,
    title: source.name,
    file: source,
  };
  const ui = mount(Export, { attachTo: document.body, props: { tab } });
  close.push(() => ui.unmount());
  call.mockResolvedValueOnce(null);
  await press('Export text');
  await press('Plain text');
  expect(call.mock.calls).toEqual([['pickSave', { name: 'Report-copy.txt' }]]);
});
