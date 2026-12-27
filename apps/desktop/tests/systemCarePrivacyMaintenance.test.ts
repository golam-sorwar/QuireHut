import { mount, flushPromises } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import { active, activeId, tabs } from '@/lib/store';
import ShareInspection from '@/components/system-care/privacy/ShareInspection.vue';
import AccessReview from '@/components/system-care/privacy/AccessReview.vue';
import ProblemGuide from '@/components/system-care/maintenance/ProblemGuide.vue';
import ScreenCleaning from '@/components/system-care/maintenance/ScreenCleaning.vue';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { inspectCopy } from '@/lib/system-care/privacy/sharing';
import { modals } from '@/lib/shortcuts';

const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: read }));
const context: SystemCareContext = {
  tabId: 'test',
  revision: 4,
  visible: true,
  busy: false,
  error: '',
  snapshot: null,
  folder: null,
};
const file = { handle: 'temporary-handle', name: 'example', revision: 'one', bytes: 1234, error: null, info: null };
afterEach(() => {
  read.mockReset();
  tabs.splice(1);
  activeId.value = 'home';
});

it.each([
  ['pdf', 'sanitise'],
  ['image', 'image-privacy'],
])('opens the %s copy tool only for the freshly picked source', async (type, tool) => {
  const panel = mount(ShareInspection, { props: { context } });
  read
    .mockResolvedValueOnce([file])
    .mockResolvedValueOnce({ ...file, info: { type, signed: false, metadata: [], hasGps: false } })
    .mockResolvedValueOnce([]);
  await panel.get('[data-testid=sc-share-prepare]').trigger('click');
  await flushPromises();
  expect(active.value).toMatchObject({ kind: 'tool', tool, files: [{ handle: file.handle }] });
  expect(panel.html()).not.toContain('temporary-handle');
  expect(read.mock.calls.map(([cmd]) => cmd)).toEqual(
    type === 'pdf' ? ['pickFiles', 'inspect', 'hidden'] : ['pickFiles', 'inspect'],
  );
  panel.unmount();
});

it('releases the private selection if the copy tool declines it or its revision changes', async () => {
  for (const revision of ['one', 'changed']) {
    const transfer = vi.fn(() => false);
    read
      .mockResolvedValueOnce([file])
      .mockResolvedValueOnce({ ...file, revision, info: { type: 'image', metadata: [] } })
      .mockResolvedValueOnce(null);
    const checked = inspectCopy(() => true, transfer);
    if (revision === 'one') await expect(checked).resolves.toMatchObject({ kind: 'Photo' });
    else await expect(checked).rejects.toThrow();
    expect(transfer).toHaveBeenCalledTimes(revision === 'one' ? 1 : 0);
    expect(read).toHaveBeenLastCalledWith('forget', { handles: [file.handle] });
  }
});

it('only opens a fixed settings destination on supported desktops and keeps manual guidance on failure', async () => {
  const panel = mount(AccessReview, { props: { platform: 'linux' } });
  expect(panel.find('[data-testid=sc-system-privacy]').exists()).toBe(false);
  await panel.setProps({ platform: 'macos' });
  await panel.get('[data-testid=sc-permission-removing]').trigger('click');
  read.mockRejectedValueOnce(new Error('private-error'));
  await panel.get('[data-testid=sc-system-privacy]').trigger('click');
  await flushPromises();
  expect(read).toHaveBeenCalledWith('carePrivacySettings');
  expect(panel.text()).toContain('Couldn’t open settings');
  expect(panel.text()).not.toContain('private-error');
  await panel.get('[data-testid=sc-permission-warnings]').trigger('click');
  expect(panel.find('[data-testid=sc-system-privacy]').exists()).toBe(false);
  panel.unmount();
});

it('checks an existing save without retaining the name, reading contents or inferring the latest revision', async () => {
  const panel = mount(ProblemGuide, { props: { context, expired: false } });
  read.mockResolvedValueOnce([file]).mockResolvedValueOnce(null);
  await panel.get('[data-testid=sc-check-saved]').trigger('click');
  await flushPromises();
  expect(read.mock.calls.map(([cmd]) => cmd)).toEqual(['pickFiles', 'forget']);
  expect(panel.text()).toContain('latest changes');
  expect(panel.html()).not.toContain('temporary-handle');
  expect(panel.html()).not.toContain('example');
  await panel.get('[data-testid=sc-help-save]').trigger('click');
  await panel.get('section button').trigger('click');
  expect(panel.emitted('request')).toEqual([[{ type: 'choose-folder' }]]);
  expect(panel.text()).toContain('Write access is untested');
  panel.unmount();
});

it('routes problems to the matching review and leaves browser and backup settings with their owners', async () => {
  const panel = mount(ProblemGuide, { props: { context, expired: false } });
  await panel.get('[data-testid=sc-help-website]').trigger('click');
  await panel.get('section .care-actions button').trigger('click');
  await panel.get('section button.primary').trigger('click');
  await panel.get('[data-testid=sc-help-slow]').trigger('click');
  await panel.get('section button.primary').trigger('click');
  await panel.get('[data-testid=sc-help-space]').trigger('click');
  expect(panel.text()).toContain('not checked');
  await panel.get('section button.primary').trigger('click');
  expect(panel.emitted('space')).toHaveLength(1);
  await panel.get('section .care-actions button:last-child').trigger('click');
  expect(read).not.toHaveBeenCalled();
  read.mockResolvedValueOnce({ source: 'Timeshift', recordedAt: 1_700_000_000_000, snapshot: true });
  await panel.get('[data-testid=sc-help-backups]').trigger('click');
  await flushPromises();
  expect(read.mock.calls).toEqual([['careBackup']]);
  expect(panel.text()).toContain('Timeshift snapshot record');
  expect(panel.text()).toContain('cannot confirm a separate backup');
  expect(panel.text()).toContain('Test restoring');
  expect(panel.emitted('request')).toEqual([
    [{ type: 'navigate', section: 'privacy', task: 'site' }],
    [{ type: 'navigate', section: 'performance', task: 'activity' }],
    [{ type: 'navigate', section: 'cleanup', task: 'recovery' }],
  ]);
  panel.unmount();
});

it('exits the dark screen by Escape, by button or on hiding and restores shortcut handling', async () => {
  const start = modals.open;
  const panel = mount(ScreenCleaning, { props: { visible: true }, attachTo: document.body });
  try {
    for (const exit of ['escape', 'button', 'hide']) {
      await panel.get('[data-testid=sc-screen-start]').trigger('click');
      await flushPromises();
      const button = document.querySelector<HTMLButtonElement>('[data-testid=sc-screen-exit]')!;
      expect(button.textContent).toContain('Exit');
      expect(modals.open).toBe(start + 1);
      if (exit === 'escape') button.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      else if (exit === 'button') button.click();
      else await panel.setProps({ visible: false });
      await flushPromises();
      expect(modals.open).toBe(start);
      expect(document.querySelector('[data-testid=sc-screen-exit]')).toBeNull();
    }
  } finally {
    panel.unmount();
  }
});
