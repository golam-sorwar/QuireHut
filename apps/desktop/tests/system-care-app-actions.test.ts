import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import BatchRemoval from '@/components/system-care/apps/BatchRemoval.vue';
import LoginItems from '@/components/system-care/apps/LoginItems.vue';
import OrphanFiles from '@/components/system-care/apps/OrphanFiles.vue';
import RelatedFiles from '@/components/system-care/apps/RelatedFiles.vue';
import RemovalReview from '@/components/system-care/apps/RemovalReview.vue';
import QuitApp from '@/components/system-care/performance/QuitApp.vue';
import type { SystemCareContext } from '@/lib/system-care/contract';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
enableAutoUnmount(afterEach);
beforeEach(() => call.mockReset().mockResolvedValue(null));
const id = (name: string) => `[data-testid="${name}"]`;
const sent = (name: string) => call.mock.calls.filter(([command]) => command === name);

const review = {
  plan: 'app-plan',
  name: 'Sample Notes',
  detail: 'Example app',
  state: 'ready',
  method: 'trash',
  leftovers: false,
  related: true,
};
const context: SystemCareContext = {
  tabId: 'apps',
  revision: 1,
  visible: true,
  busy: false,
  error: '',
  snapshot: null,
  folder: null,
};
const files = {
  plan: 'file-plan',
  appName: review.name,
  reset: false,
  copy: false,
  kept: ['TEAM.com.example.Notes'],
  groups: [
    { id: 'cache', category: 'Caches', name: 'com.example.Notes', bytes: 2048, partial: false, selected: true },
    { id: 'data', category: 'App data', name: 'com.example.Notes', bytes: 1024, partial: true, selected: false },
  ],
};

it('moves only the chosen files of an app and never names an app to the engine', async () => {
  call.mockResolvedValueOnce(files).mockResolvedValueOnce([
    { id: 'cache', name: 'a', status: 'trashed' },
    { id: 'data', name: 'b', status: 'skipped' },
  ]);
  const wrapper = mount(RelatedFiles, { props: { plan: 'app-plan' } });
  await flushPromises();
  expect(call.mock.calls).toEqual([['careAppRelated', { plan: 'app-plan', reset: false }]]);
  const boxes = wrapper.findAll('input');
  expect(boxes.map((box) => (box.element as HTMLInputElement).checked)).toEqual([true, false]);
  expect(wrapper.text()).toContain('TEAM.com.example.Notes');
  expect(wrapper.text()).toMatch(/Caches.*(?<!At least )2\.\d+ KB.*App data.*At least 1\.\d+ KB/);
  expect(wrapper.get(id('sc-related-move')).text()).not.toContain('At least');
  await boxes[1]!.setValue(true);
  expect(wrapper.get(id('sc-related-move')).text()).toMatch(/2 items to Trash · At least 3\.\d+ KB/);
  await wrapper.get(id('sc-related-move')).trigger('click');
  await flushPromises();
  expect(call).toHaveBeenLastCalledWith('careAppTrashRelated', { plan: 'file-plan', items: ['cache', 'data'] });
  expect(wrapper.get(id('sc-related-note')).text()).toMatch(/1 item moved to Trash.*1 item changed/);
});

it('says that another copy of the app still uses the files and offers none', async () => {
  call.mockResolvedValue({ ...files, plan: '', copy: true, groups: [], kept: [] });
  for (const reset of [false, true]) {
    const wrapper = mount(RelatedFiles, { props: { plan: 'app-plan', reset } });
    await flushPromises();
    expect(wrapper.get(id('sc-related-copy')).text()).toContain(reset ? 'more than one copy' : 'Another copy');
    expect(wrapper.find('input').exists() || wrapper.find(id('sc-related-move')).exists()).toBe(false);
  }
});

it('offers the other files only after the app is verified as gone', async () => {
  call
    .mockResolvedValueOnce(review)
    .mockResolvedValueOnce({ ...files, reset: true })
    .mockResolvedValueOnce({ ...review, state: 'requested' })
    .mockResolvedValueOnce({ ...review, state: 'absent' })
    .mockResolvedValueOnce(files);
  const wrapper = mount(RemovalReview, { props: { context, token: 'app', name: review.name } });
  await wrapper.get(id('sc-app-review')).trigger('click');
  await flushPromises();
  await wrapper.get(id('sc-app-saved')).setValue(true);
  await wrapper.get(id('sc-app-submit')).trigger('click');
  await flushPromises();
  expect(wrapper.find(id('sc-app-related')).exists()).toBe(false);
  await wrapper.get(id('sc-app-verify')).trigger('click');
  await flushPromises();
  await wrapper.get(id('sc-app-related')).trigger('click');
  await flushPromises();
  expect(call).toHaveBeenLastCalledWith('careAppRelated', { plan: 'app-plan', reset: false });
});

it('resets only an app whose identifier is known', async () => {
  call.mockResolvedValueOnce({ ...review, related: false });
  const wrapper = mount(RemovalReview, { props: { context, token: 'app', name: review.name } });
  await wrapper.get(id('sc-app-reset')).trigger('click');
  await flushPromises();
  expect(wrapper.text()).toContain('no identifier');
  expect(sent('careAppRelated')).toHaveLength(0);
  call.mockResolvedValueOnce(review).mockResolvedValueOnce({ ...files, reset: true });
  await wrapper.get(id('sc-app-reset')).trigger('click');
  await flushPromises();
  expect(call).toHaveBeenLastCalledWith('careAppRelated', { plan: 'app-plan', reset: true });
  expect(wrapper.text()).toContain('sign in again');
});

it('hands an uninstaller that needs the system over to the app manager', async () => {
  const own = { ...review, method: 'uninstaller', related: false };
  call.mockResolvedValueOnce(own).mockResolvedValueOnce({ ...own, state: 'settings' });
  const wrapper = mount(RemovalReview, { props: { context, token: 'app', name: review.name } });
  await wrapper.get(id('sc-app-review')).trigger('click');
  await flushPromises();
  const submit = wrapper.get(id('sc-app-submit'));
  expect(submit.text()).toContain('Start its uninstaller');
  await wrapper.get(id('sc-app-saved')).setValue(true);
  expect(submit.attributes('disabled')).toBeDefined();
  await wrapper.get(id('sc-app-confirmation')).setValue(review.name);
  await submit.trigger('click');
  await flushPromises();
  expect(wrapper.text()).toContain('app manager');
});

it('asks before a protective login item is turned off and undoes it with one click', async () => {
  const item = { token: 'a', name: 'Sample Backup', source: 'Launch agent', enabled: true, caution: 'May stop your backups.' };
  call.mockResolvedValueOnce([item]).mockResolvedValueOnce(false).mockResolvedValueOnce(true);
  const wrapper = mount(LoginItems);
  await flushPromises();
  await wrapper.get('[aria-label="Turn off Sample Backup"]').trigger('click');
  expect(sent('careSetLoginItem')).toHaveLength(0);
  expect(wrapper.text()).not.toContain('before you close this list');
  expect(wrapper.get('[role=alert]').text()).toContain('May stop your backups.');
  await wrapper.get(id('sc-login-confirm')).trigger('click');
  await flushPromises();
  expect(call).toHaveBeenLastCalledWith('careSetLoginItem', { token: 'a', enabled: false, confirmed: true });
  await wrapper.get('[aria-label="Turn on Sample Backup"]').trigger('click');
  await flushPromises();
  expect(call).toHaveBeenLastCalledWith('careSetLoginItem', { token: 'a', enabled: true, confirmed: false });
});

it('says before a change that an entry on Linux or Windows may not go back exactly', async () => {
  call.mockResolvedValueOnce([{ token: 'a', name: 'Sample', source: 'Autostart', enabled: true }]);
  const wrapper = mount(LoginItems);
  await flushPromises();
  expect(wrapper.text()).toContain('Turn an item on again before you close this list to put it back exactly.');
});

it('selects no file without an app and gives no action when an app was not read', async () => {
  const old = { token: 't', name: 'org.gone.Old', category: 'Caches', bytes: 0, partial: true };
  call.mockResolvedValueOnce({ complete: true, limited: false, skipped: [], items: [old, { ...old, token: undefined }] });
  const wrapper = mount(OrphanFiles);
  await flushPromises();
  expect(wrapper.findAll('input')).toHaveLength(1);
  expect((wrapper.get('input').element as HTMLInputElement).checked).toBe(false);
  expect(wrapper.text()).toContain('Not sure');
  expect(wrapper.text()).toContain('Size unknown');
  expect(wrapper.text()).toContain('drive that is not connected');
  expect(wrapper.get(id('sc-orphans-move')).attributes('disabled')).toBeDefined();
  call.mockResolvedValueOnce({ complete: false, limited: false, skipped: ['Broken.app'], items: [{ ...old, token: undefined }] });
  const other = mount(OrphanFiles);
  await flushPromises();
  expect(other.text()).toContain('Broken.app');
  expect(other.find('input').exists()).toBe(false);
  expect(other.find(id('sc-orphans-move')).exists()).toBe(false);
});

it('removes several apps with one confirmation and leaves uninstallers to their own page', async () => {
  const other = { ...review, plan: 'other-plan', name: 'Sample Suite', method: 'uninstaller' };
  call.mockImplementation(async (command: string, args: { token?: string }) => {
    if (command === 'careAppReview') return args.token === 'one' ? review : other;
    if (command === 'careAppBatchRemove') return [{ plan: 'app-plan', name: review.name, state: 'requested' }];
    return null;
  });
  const wrapper = mount(BatchRemoval, {
    props: {
      apps: [
        { token: 'one', name: review.name },
        { token: 'two', name: other.name },
      ],
    },
  });
  for (const box of wrapper.findAll('input[type=checkbox]')) await box.setValue(true);
  await wrapper.get(id('sc-batch-check')).trigger('click');
  await flushPromises();
  expect(wrapper.get(id('sc-batch-list')).text()).not.toContain('Sample Suite');
  expect(wrapper.text()).toContain('Remove on their own page: Sample Suite');
  expect(call).toHaveBeenCalledWith('careAppDismiss', { plan: 'other-plan' });
  const remove = wrapper.get(id('sc-batch-remove'));
  expect(remove.attributes('disabled')).toBeDefined();
  await wrapper.get(id('sc-batch-saved')).setValue(true);
  await remove.trigger('click');
  await flushPromises();
  expect(sent('careAppBatchRemove')).toEqual([['careAppBatchRemove', { plans: ['app-plan'], confirmation: 'REMOVE' }]]);
  expect(wrapper.get(id('sc-batch-results')).text()).toContain('Request sent');
});

it('offers force only after a normal request and confirms the loss of unsaved work', async () => {
  call.mockResolvedValue(true);
  const wrapper = mount(QuitApp, { props: { token: 'q', name: 'Sample Editor' } });
  expect(wrapper.find(id('sc-force')).exists()).toBe(false);
  await wrapper.get(id('sc-quit')).trigger('click');
  await flushPromises();
  expect(call).toHaveBeenLastCalledWith('careQuitApp', { token: 'q', force: false });
  await wrapper.setProps({ token: 'r', asked: true });
  await wrapper.get(id('sc-force')).trigger('click');
  expect(sent('careQuitApp')).toHaveLength(1);
  expect(wrapper.get('[role=alert]').text()).toContain('not saved is lost');
  await wrapper.get(id('sc-force-confirm')).trigger('click');
  await flushPromises();
  expect(call).toHaveBeenLastCalledWith('careQuitApp', { token: 'r', force: true });
});
