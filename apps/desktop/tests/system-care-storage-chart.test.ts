import { mount } from '@vue/test-utils';
import { expect, it } from 'vitest';
import StoragePanel from '@/components/system-care/storage/StoragePanel.vue';
import type { SystemCareContext } from '@/lib/system-care/contract';

it('filters by measured category without rescaling listed bytes to fill a partial reading', async () => {
  const entry = { files: 1, skipped: 0, allocated: null, directory: false };
  const context: SystemCareContext = {
    visible: true,
    tabId: 'chart',
    busy: false,
    error: '',
    revision: 1,
    recursive: true,
    folder: { grant: 'test', name: 'Selection' },
    snapshot: {
      observedAt: 1,
      platform: 'linux',
      version: '1',
      scratchFree: null,
      scratchMissing: false,
      temporaryBytes: 0,
      recoveryCount: 0,
      captureCount: 0,
      unsavedCount: 0,
      activeCount: 0,
      draftCount: 0,
      reservedMemoryMiB: 0,
      encoderSlots: 0,
      keepRecents: true,
      keepUnsaved: true,
      mailAutoStart: null,
      onBattery: null,
      freeMemoryMiB: null,
      cores: 4,
      folder: {
        free: null,
        samePool: null,
        allocated: null,
        truncated: true,
        linked: 0,
        skipped: 0,
        logical: 100,
        directories: 1,
        files: 4,
        rows: [
          { ...entry, name: 'Image.PNG', logical: 25 },
          { ...entry, name: 'Folder.png', directory: true, logical: 35 },
          { ...entry, name: 'Draft.pdf', logical: 30 },
        ],
      },
    },
  };
  const panel = mount(StoragePanel, { props: { context } });
  const pictures = panel.get<HTMLButtonElement>('button[aria-label^="Filter by Pictures"]');
  expect(pictures.element.style.width).toBe('25%');
  expect(panel.findAll('tbody tr')).toHaveLength(3);
  await pictures.trigger('click');
  expect(panel.findAll('tbody tr')).toHaveLength(1);
  expect(panel.get('tbody').text()).toContain('Image.PNG');
  expect(pictures.attributes('aria-pressed')).toBe('true');
  await pictures.trigger('click');
  expect(panel.findAll('tbody tr')).toHaveLength(3);
  await panel.get('button[aria-label^="Filter by Folders"]').trigger('click');
  expect(panel.get('tbody').text()).toContain('Folder.png');
  await panel.setProps({ context: { ...context, revision: 2 } });
  expect(panel.findAll('tbody tr')).toHaveLength(3);
  expect(panel.emitted('request')).toBeUndefined();
  panel.unmount();
});
