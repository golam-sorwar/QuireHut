import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';
const bridge = vi.hoisted(() => ({ run: vi.fn(), listen: vi.fn(), save: vi.fn().mockResolvedValue(null) }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  native: true,
  updater: bridge.run,
  updateEvents: bridge.listen,
  call: bridge.save,
}));
import UpdatesPanel from '@/components/UpdatesPanel.vue';
import { modals } from '@/lib/shortcuts';
import { activeId, settings, tabs, unsaved, savingSettings } from '@/lib/store';
import { settingsAt } from '@/lib/components';
import {
  updates as u,
  cancelDownload,
  checkUpdates,
  downloadUpdate,
  installUpdate,
  startUpdates,
  openUpdates,
  blocked,
  underway,
} from '@/lib/updates';
const offer = { version: '9.0.0', notes: 'Improved printing <img src="https://invalid.test">', canInstall: true };
let stop: (() => void) | undefined;
beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  Object.assign(u, { phase: 'idle', offer: null, confirm: false, error: '', checked: 0, cancelled: false, automatic: false });
  settings.checkUpdates = false;
  settings.downloadUpdates = false;
  bridge.listen.mockResolvedValue(() => {});
});
afterEach(() => {
  stop?.();
  stop = undefined;
  unsaved.clear();
  tabs.splice(1);
  activeId.value = 'home';
  settingsAt.value = '';
  savingSettings.value = 0;
  modals.open = 0;
});
it('opens Settings even while a dialog is up or an install is in progress', () => {
  modals.open = 1;
  u.phase = 'installing';
  openUpdates();
  expect(activeId.value).toBe('settings');
  expect(settingsAt.value).toBe('');
  modals.open = 0;
  u.phase = 'available';
  openUpdates();
  expect(settingsAt.value).toBe('Updates');
  expect(activeId.value).toBe('settings');
});
it('does not contact GitHub by default; the native shortcut opens Updates and checks once', async () => {
  stop = await startUpdates();
  expect(bridge.run).not.toHaveBeenCalled();
  bridge.run.mockResolvedValueOnce(null);
  bridge.listen.mock.calls[0]![0](true);
  await flushPromises();
  expect(activeId.value).toBe('settings');
  expect(settingsAt.value).toBe('Updates');
  expect(bridge.run).toHaveBeenCalledExactlyOnceWith('check');
  expect(u.phase).toBe('current');
});
it('checks at most once per day in automatic mode and never installs in the background', async () => {
  settings.checkUpdates = true;
  settings.downloadUpdates = true;
  bridge.run.mockResolvedValueOnce(offer).mockResolvedValueOnce(null);
  stop = await startUpdates();
  await flushPromises();
  expect(bridge.run.mock.calls).toEqual([['check'], ['download']]);
  expect(u.phase).toBe('ready');
  stop?.();
  u.phase = 'idle';
  u.offer = null;
  stop = await startUpdates();
  await flushPromises();
  expect(bridge.run).toHaveBeenCalledTimes(2);
});
it('shows plain-text notes, progress and cancellation, and allows retry', async () => {
  stop = await startUpdates();
  const panel = mount(UpdatesPanel);
  bridge.run.mockResolvedValueOnce(offer);
  await panel.get('button.btn.primary').trigger('click');
  await flushPromises();
  expect(panel.text()).toContain('Improved printing');
  expect(panel.find('.notes img').exists()).toBe(false);
  let cancel!: () => void;
  bridge.run
    .mockImplementationOnce(
      () =>
        new Promise((_, reject) => {
          cancel = () => reject('cancelled');
        }),
    )
    .mockImplementationOnce(() => cancel());
  await panel.get('button.btn.primary').trigger('click');
  bridge.listen.mock.calls[0]![1](50, 200);
  await nextTick();
  expect(panel.text()).toContain('25%');
  await panel.get('.summary button').trigger('click');
  await flushPromises();
  expect(panel.text()).toContain('Download cancelled');
  bridge.run.mockResolvedValueOnce(null);
  await downloadUpdate();
  expect(u.phase).toBe('ready');
  panel.unmount();
});
it('requires confirmation and rechecks unsaved work and pending settings writes before installation', async () => {
  u.offer = offer;
  u.phase = 'ready';
  await installUpdate();
  expect(bridge.run).not.toHaveBeenCalled();
  openUpdates();
  unsaved.set('settings', () => true);
  u.confirm = true;
  expect(blocked.value).toContain('Save or close');
  await installUpdate();
  unsaved.clear();
  savingSettings.value = 1;
  await installUpdate();
  expect(bridge.run).not.toHaveBeenCalled();
  savingSettings.value = 0;
  bridge.run.mockRejectedValueOnce('install');
  await installUpdate();
  expect(bridge.run).toHaveBeenCalledExactlyOnceWith('install');
  expect(u.phase).toBe('available');
  expect(u.error).toContain('Installation failed');
});

it('keeps the verified download when Browser stays open and requires confirmation to retry', async () => {
  Object.assign(u, { offer, phase: 'ready', confirm: true });
  bridge.run.mockRejectedValueOnce('browser');
  await installUpdate();
  expect(u.phase).toBe('ready');
  expect(u.error).toContain('Close Browser');
  expect(u.confirm).toBe(false);
  await installUpdate();
  expect(bridge.run).toHaveBeenCalledExactlyOnceWith('install');
  u.confirm = true;
  bridge.run.mockResolvedValueOnce(null);
  await installUpdate();
  expect(bridge.run.mock.calls).toEqual([['install'], ['install']]);
  expect(u.phase).toBe('installing');
});

it('rechecks the page after Browser closes, including work the broker cannot see', async () => {
  openUpdates();
  Object.assign(u, { offer, phase: 'ready', confirm: true });
  const page = window as Window & { quireHutUpdateReady?: () => boolean };
  let finish!: () => void;
  bridge.run.mockImplementationOnce(() => new Promise((_, reject) => (finish = () => reject('work'))));
  const attempt = installUpdate();
  expect(page.quireHutUpdateReady?.()).toBe(true);
  tabs.push({ id: 'article', kind: 'tool', title: 'Article.md', tool: 'markdown-studio', files: [] });
  activeId.value = 'article';
  expect(page.quireHutUpdateReady?.()).toBe(false);
  activeId.value = 'settings';
  savingSettings.value = 1;
  expect(page.quireHutUpdateReady?.()).toBe(false);
  savingSettings.value = 0;
  unsaved.set('settings', () => true);
  expect(page.quireHutUpdateReady?.()).toBe(false);
  finish();
  await attempt;
  expect(page.quireHutUpdateReady).toBeUndefined();
  expect(u.phase).toBe('ready');
});

it('starts a background download when downloads are turned on for an offered update', async () => {
  stop = await startUpdates();
  u.offer = offer;
  u.phase = 'available';
  bridge.run.mockResolvedValueOnce(null);
  settings.checkUpdates = true;
  settings.downloadUpdates = true;
  await flushPromises();
  expect(bridge.run.mock.calls).toEqual([['download']]);
  expect(u.phase).toBe('ready');
});

it('drops an untrusted offer and recovers after a network failure', async () => {
  bridge.run.mockRejectedValueOnce('network').mockResolvedValueOnce(offer).mockRejectedValueOnce('signature');
  await checkUpdates();
  expect(u.error).toContain('connection');
  await checkUpdates();
  await downloadUpdate();
  expect(u.phase).toBe('idle');
  expect(u.offer).toBeNull();
  expect(u.error).toContain('signature');
});

/** A download that runs until it is cancelled. */
function slowDownloads(version: () => string) {
  let stop!: (reason: string) => void;
  bridge.run.mockImplementation((what: string) => {
    if (what === 'check') return Promise.resolve({ ...offer, version: version() });
    if (what === 'download') return new Promise((_, reject) => (stop = reject));
    if (what === 'cancel') stop('cancelled');
    return Promise.resolve();
  });
  return () => bridge.run.mock.calls.filter((c) => c[0] === 'download').length;
}

it('keeps a cancelled download cancelled until the person retries or a newer version appears', async () => {
  let version = '9.0.0';
  const downloads = slowDownloads(() => version);
  settings.checkUpdates = true;
  settings.downloadUpdates = true;
  stop = await startUpdates();
  await flushPromises();
  expect(downloads()).toBe(1);
  await cancelDownload();
  await flushPromises();
  // An unrelated preference being saved, then the setting switched off and on again.
  savingSettings.value = 1;
  await flushPromises();
  savingSettings.value = 0;
  await flushPromises();
  settings.downloadUpdates = false;
  await flushPromises();
  settings.downloadUpdates = true;
  await flushPromises();
  await checkUpdates();
  expect(downloads()).toBe(1);
  expect(u.phase).toBe('available');
  version = '9.0.1';
  void checkUpdates();
  await flushPromises();
  expect(downloads()).toBe(2);
  await cancelDownload();
  await flushPromises();
  void downloadUpdate();
  await flushPromises();
  expect(downloads()).toBe(3);
});

it('does not repeat a failed download when another preference is saved', async () => {
  bridge.run.mockImplementation((what: string) => (what === 'download' ? Promise.reject('network') : Promise.resolve(offer)));
  settings.checkUpdates = true;
  settings.downloadUpdates = true;
  stop = await startUpdates();
  await flushPromises();
  savingSettings.value = 1;
  await flushPromises();
  savingSettings.value = 0;
  await flushPromises();
  expect(bridge.run.mock.calls.filter((c) => c[0] === 'download')).toHaveLength(1);
});

it('lets an update install over pages with nothing to lose, but not over ones that may hold work', async () => {
  const page = (tool: string) => ({ id: tool, kind: 'tool' as const, title: tool, tool, files: [] });
  tabs.push(page('files'), page('compare'), page('check'), page('copy-files'), page('markdown-studio'));
  expect(blocked.value).toBe('');
  underway.value = 1;
  expect(blocked.value).toContain('running');
  underway.value = 0;
  tabs.push(page('developer-tools'));
  expect(blocked.value).toContain('developer-tools');
  unsaved.set('developer-tools', () => false);
  expect(blocked.value).toBe('');
  unsaved.set('markdown-studio', () => true);
  expect(blocked.value).toContain('markdown-studio');
});

it('says so when there is no room for the update, and keeps the download', async () => {
  u.offer = offer;
  u.phase = 'available';
  bridge.run.mockRejectedValueOnce('space');
  await downloadUpdate();
  expect(u.error).toContain('free disk space');
  u.phase = 'ready';
  u.confirm = true;
  bridge.run.mockRejectedValueOnce('space');
  await installUpdate();
  expect(u.error).toContain('free disk space');
  expect(u.phase).toBe('ready');
});

it('holds the installation back for a quick note that could not be saved, and lets it be tried again', async () => {
  u.offer = offer;
  u.phase = 'ready';
  u.confirm = true;
  bridge.run.mockRejectedValueOnce('note');
  await installUpdate();
  expect(u.error).toContain('quick note couldn’t be saved');
  expect(u.error).toContain('nothing was installed');
  // Nothing has to be downloaded again.
  expect(u.phase).toBe('ready');
  u.confirm = true;
  bridge.run.mockResolvedValueOnce(null);
  await installUpdate();
  expect(bridge.run.mock.calls).toEqual([['install'], ['install']]);
});

it('clears a stale up-to-date status if the next check fails', async () => {
  bridge.run.mockResolvedValueOnce(null).mockRejectedValueOnce('network');
  await checkUpdates();
  expect(u.phase).toBe('current');
  await checkUpdates();
  expect(u.phase).toBe('idle');
  expect(u.error).toContain('connection');
});

it('does not retry a cancelled download when unrelated preferences are saved', async () => {
  settings.checkUpdates = settings.downloadUpdates = true;
  bridge.run.mockResolvedValueOnce(offer).mockRejectedValueOnce('cancelled');
  stop = await startUpdates();
  await flushPromises();
  expect(u.cancelled).toBe(true);
  savingSettings.value = 1;
  await nextTick();
  savingSettings.value = 0;
  await flushPromises();
  expect(bridge.run.mock.calls).toEqual([['check'], ['download']]);
});

it('reports an uncertain installation without offering to repeat it', async () => {
  u.offer = offer;
  u.phase = 'ready';
  u.confirm = true;
  bridge.run.mockRejectedValueOnce('durability');
  await installUpdate();
  expect(u.error).toContain('could not confirm');
  expect(u.phase).toBe('idle');
  expect(u.offer).toBeNull();
});
