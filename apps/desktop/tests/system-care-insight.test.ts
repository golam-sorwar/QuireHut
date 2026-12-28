import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import FileUse from '@/components/system-care/performance/FileUse.vue';
import BackupStatus from '@/components/system-care/maintenance/BackupStatus.vue';
import ProblemGuide from '@/components/system-care/maintenance/ProblemGuide.vue';

const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', () => ({ call: read }));
enableAutoUnmount(afterEach);
afterEach(() => {
  read.mockReset();
});

const example = { name: 'Report.pdf', applications: ['Viewer', 'Editor'], volume: false, partial: false };
const snap = { source: 'Time Machine', snapshot: true, recordedAt: 1_700_000_000_000 };
const choose = '[data-testid=sc-file-use]';
const drive = '[data-testid=sc-volume-use]';
const run = '[data-testid=sc-backup-check]';

describe('File and volume checks', () => {
  it.each(['macos', 'windows', 'linux'])('only checks an explicit file selection on %s', async (platform) => {
    const panel = mount(FileUse, { props: { platform, busy: false } });
    expect(read).not.toHaveBeenCalled();
    expect(panel.find(drive).exists()).toBe(true);
    read.mockResolvedValueOnce(example).mockResolvedValueOnce(null);
    await panel.get(choose).trigger('click');
    await flushPromises();
    expect(read.mock.calls).toEqual([['careFileUse']]);
    expect(panel.text()).toContain('Viewer');
    expect(panel.text()).toContain('Editor');
    expect(panel.text()).toContain('Save your work');
    await panel.get(choose).trigger('click');
    await flushPromises();
    expect(panel.text()).not.toContain('Viewer');
    expect(panel.text()).not.toContain('Couldn’t');
  });
  it('keeps Windows drive findings explicitly limited to apps running from the selected drive', async () => {
    read.mockResolvedValueOnce({ ...example, name: 'Selected drive', partial: true, volume: true });
    const panel = mount(FileUse, { props: { platform: 'windows', busy: false } });
    await panel.get(drive).trigger('click');
    await flushPromises();
    expect(panel.text()).toContain('Apps running from this drive');
    expect(panel.text()).toContain('Apps running elsewhere may still have files open here');
    expect(panel.text()).toContain('Viewer');
    expect(read.mock.calls).toEqual([['careVolumeUse']]);
  });
  it('says that a file without a known app was only partly checked', async () => {
    read.mockResolvedValueOnce({ ...example, applications: [], partial: true });
    const panel = mount(FileUse, { props: { platform: 'macos', busy: false } });
    await panel.get('[data-testid="sc-file-use"]').trigger('click');
    await flushPromises();
    expect(panel.text()).toContain('No app was identified in this check.');
    expect(panel.text()).toContain('Only part of the list could be checked.');
    expect(panel.text()).toContain('Other apps may still be using it.');
  });
  it('distinguishes partial drive checks and does not promise safe ejection', async () => {
    read.mockResolvedValueOnce({ ...example, name: 'Selected drive', applications: [], partial: true, volume: true });
    const panel = mount(FileUse, { props: { platform: 'macos', busy: false } });
    await panel.get(drive).trigger('click');
    await flushPromises();
    expect(read.mock.calls).toEqual([['careVolumeUse']]);
    expect(panel.text()).toContain('Only part');
    expect(panel.text()).toContain('Other apps may still be using it');
    expect(panel.text()).toContain('system eject');
  });
  it('suppresses repeat lookups while busy and never displays native errors or commands', async () => {
    const panel = mount(FileUse, { props: { platform: 'linux', busy: true } });
    await panel.get(choose).trigger('click');
    expect(read).not.toHaveBeenCalled();
    await panel.setProps({ busy: false });
    read
      .mockRejectedValueOnce(new Error('/private/data'))
      .mockResolvedValueOnce({ ...example, applications: ['Editor --private'] });
    for (let i = 0; i < 2; i++) {
      await panel.get(choose).trigger('click');
      await flushPromises();
      expect(panel.text()).toContain('Couldn’t');
      expect(panel.text()).not.toContain('private');
    }
  });
});

describe('Backup records', () => {
  it.each(['Timeshift', 'Time Machine'])('labels %s snapshot evidence separately', async (source) => {
    read.mockResolvedValueOnce({ ...snap, source });
    const card = mount(BackupStatus, { props: { busy: false } });
    expect(read).not.toHaveBeenCalled();
    await card.get(run).trigger('click');
    await flushPromises();
    expect(read.mock.calls).toEqual([['careBackup']]);
    expect(card.text()).toContain(source + ' snapshot record');
    expect(card.text()).toContain('cannot confirm a separate backup');
    expect(card.text()).toContain('2023');
  });
  it('distinguishes Windows Backup success events and discards stale evidence on failure', async () => {
    read
      .mockResolvedValueOnce({ ...snap, source: 'Windows Backup', snapshot: false })
      .mockRejectedValueOnce(new Error('private'));
    const card = mount(BackupStatus, { props: { busy: false, automatic: true } });
    await flushPromises();
    expect(card.text()).toContain('Windows Backup success record');
    await card.get(run).trigger('click');
    await flushPromises();
    expect(card.text()).toContain('Last successful backup unknown');
    expect(card.text()).not.toContain('2023');
    expect(card.text()).not.toContain('private');
  });
  it.each([{ recordedAt: null }, { recordedAt: Date.now() + 1_000_000 }, { source: '/private/data' }, { snapshot: false }])(
    'rejects unverifiable readings %o',
    async (value) => {
      read.mockResolvedValueOnce({ ...snap, ...value });
      const card = mount(BackupStatus, { props: { busy: false, automatic: true } });
      await flushPromises();
      expect(card.text()).toContain('Last successful backup unknown');
      expect(card.text()).not.toContain('private');
    },
  );
  it('drops late replies when the tab changes', async () => {
    const context = { tabId: 'one', revision: 1, visible: true, busy: false, error: '', snapshot: null, folder: null };
    const panel = mount(ProblemGuide, { props: { context, expired: false } });
    let resolve!: (value: typeof snap) => void;
    read
      .mockReturnValueOnce(
        new Promise<typeof snap>((done) => {
          resolve = done;
        }),
      )
      .mockResolvedValueOnce(null);
    expect(read).not.toHaveBeenCalled();
    await panel.get('[data-testid=sc-help-backups]').trigger('click');
    await panel.setProps({ context: { ...context, tabId: 'two' } });
    resolve(snap);
    await flushPromises();
    expect(read.mock.calls).toEqual([['careBackup'], ['careBackup']]);
    expect(panel.text()).toContain('Last successful backup unknown');
    expect(panel.text()).not.toContain('2023');
  });
});
