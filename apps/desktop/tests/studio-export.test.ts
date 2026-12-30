import { mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, describe, expect, it } from 'vitest';
import {
  EXPORT_CHOICES,
  EXPORT_QUALITIES,
  canStartExport,
  describeExportError,
  estimateExportBytes,
  formatEta,
  type ExportOptions,
} from '@/capture/studio/export';
import ExportPanel from '@/capture/studio/ExportPanel.vue';

let wrapper: VueWrapper | undefined;

afterEach(() => {
  wrapper?.unmount();
  wrapper = undefined;
  document.body.innerHTML = '';
});

describe('studio export helpers', () => {
  it('always lists Save without changes first followed by MP4, WebM and GIF', () => {
    expect(EXPORT_CHOICES.map((c) => c.id)).toEqual(['copy', 'mp4', 'webm', 'gif']);
    expect(EXPORT_CHOICES.map((c) => c.label)).toEqual(['Save without changes', 'MP4', 'WebM', 'GIF']);
    expect(EXPORT_QUALITIES.map((q) => q.id)).toEqual(['small', 'balanced', 'best']);
    expect(EXPORT_QUALITIES.map((q) => q.label)).toEqual(['Small', 'Balanced', 'Best']);
  });

  it('estimates copy size from sourceBytes and ignores quality changes', () => {
    const small = estimateExportBytes(10_000, 1920, 1080, { choice: 'copy', quality: 'small' }, 8_400_000);
    const best = estimateExportBytes(10_000, 1920, 1080, { choice: 'copy', quality: 'best' }, 8_400_000);
    expect(small).toBe(8_400_000);
    expect(best).toBe(8_400_000);
    expect(estimateExportBytes(10_000, 1920, 1080, { choice: 'copy', quality: 'balanced' })).toBe(0);
    expect(estimateExportBytes(10_000, 1920, 1080, { choice: 'copy', quality: 'balanced' }, -100)).toBe(0);
  });

  it('scales re-encoded estimates cleanly across formats, qualities and dimensions', () => {
    const dur = 10_000;
    const w = 1920;
    const h = 1080;

    for (const choice of ['mp4', 'webm', 'gif'] as const) {
      const small = estimateExportBytes(dur, w, h, { choice, quality: 'small' });
      const balanced = estimateExportBytes(dur, w, h, { choice, quality: 'balanced' });
      const best = estimateExportBytes(dur, w, h, { choice, quality: 'best' });
      expect(small).toBeGreaterThan(0);
      expect(small).toBeLessThan(balanced);
      expect(balanced).toBeLessThan(best);
    }

    const webm = estimateExportBytes(dur, w, h, { choice: 'webm', quality: 'balanced' });
    const mp4 = estimateExportBytes(dur, w, h, { choice: 'mp4', quality: 'balanced' });
    const gif = estimateExportBytes(dur, w, h, { choice: 'gif', quality: 'balanced' });
    expect(webm).toBeLessThan(mp4);
    expect(mp4).toBeLessThan(gif);

    const hd = estimateExportBytes(dur, 1280, 720, { choice: 'mp4', quality: 'balanced' });
    const uhd = estimateExportBytes(dur, 3840, 2160, { choice: 'mp4', quality: 'balanced' });
    expect(hd).toBeLessThan(mp4);
    expect(mp4).toBeLessThan(uhd);

    expect(estimateExportBytes(0, w, h, { choice: 'mp4', quality: 'balanced' })).toBe(0);
    expect(estimateExportBytes(dur, 0, h, { choice: 'mp4', quality: 'balanced' })).toBe(0);
    expect(estimateExportBytes(Number.NaN, w, h, { choice: 'gif', quality: 'best' })).toBe(0);
  });

  it('formats remaining export time in calm plain words', () => {
    expect(formatEta(0)).toBe('Less than a second left');
    expect(formatEta(650)).toBe('Less than a second left');
    expect(formatEta(12_000)).toBe('About 12 s left');
    expect(formatEta(11_200)).toBe('About 12 s left');
    expect(formatEta(90_000)).toBe('About 1 min 30 s left');
    expect(formatEta(120_000)).toBe('About 2 min left');
    expect(formatEta(3_600_000)).toBe('About 1 h left');
    expect(formatEta(3_600_000 + 5 * 60_000)).toBe('About 1 h 5 min left');
    expect(formatEta(-500)).toBe('Calculating time left');
    expect(formatEta(Number.NaN)).toBe('Calculating time left');
  });

  it('describes export errors clearly without technical codes or paths', () => {
    const cancelled = describeExportError('cancelled');
    const full = describeExportError('full');
    const exists = describeExportError('exists');
    const failed = describeExportError('failed');

    expect(cancelled.toLowerCase()).toContain('cancelled');
    expect(cancelled.toLowerCase()).toContain('unchanged');
    expect(full.toLowerCase()).toContain('space');
    expect(exists.toLowerCase()).toContain('exists');
    expect(failed.toLowerCase()).toContain('unchanged');
  });

  it('allows starting only when idle and duration is positive', () => {
    expect(canStartExport({ exporting: false, durationMs: 1000 })).toBe(true);
    expect(canStartExport({ exporting: true, durationMs: 1000 })).toBe(false);
    expect(canStartExport({ exporting: false, durationMs: 0 })).toBe(false);
    expect(canStartExport({ exporting: false, durationMs: -10 })).toBe(false);
    expect(canStartExport({ exporting: false, durationMs: Number.NaN })).toBe(false);
  });
});

describe('ExportPanel.vue', () => {
  const baseProps = {
    durationMs: 10_000,
    width: 1920,
    height: 1080,
    sourceBytes: 6_500_000,
    modelValue: { choice: 'copy', quality: 'balanced' } satisfies ExportOptions,
  };

  it('renders Save without changes first, hides quality for copy, and emits updates and start', async () => {
    wrapper = mount(ExportPanel, { props: baseProps, attachTo: document.body });

    const labels = wrapper.findAll('.option-label').map((node) => node.text());
    expect(labels).toEqual(['Save without changes', 'MP4', 'WebM', 'GIF']);

    expect(wrapper.find('.quality-group').exists()).toBe(false);
    expect(wrapper.text()).toContain('6.5 MB');

    const radios = wrapper.findAll('input[type="radio"]');
    expect(radios.length).toBe(4);
    await radios[1]!.setValue(true);
    expect(wrapper.emitted('update:modelValue')?.[0]).toEqual([{ choice: 'mp4', quality: 'balanced' }]);

    await wrapper.find('button.export-btn').trigger('click');
    expect(wrapper.emitted('start')).toHaveLength(1);
  });

  it('shows quality options for MP4 and emits quality changes', async () => {
    wrapper = mount(ExportPanel, {
      props: { ...baseProps, modelValue: { choice: 'mp4', quality: 'balanced' } },
      attachTo: document.body,
    });

    expect(wrapper.find('.quality-group').exists()).toBe(true);
    expect(wrapper.findAll('.quality-label').map((node) => node.text())).toEqual(['Small', 'Balanced', 'Best']);

    const qualityInputs = wrapper.findAll('.quality-group input[type="radio"]');
    await qualityInputs[2]!.setValue(true);
    expect(wrapper.emitted('update:modelValue')?.[0]).toEqual([{ choice: 'mp4', quality: 'best' }]);
  });

  it('shows progress, ETA and Cancel while exporting, then post-export actions when done', async () => {
    wrapper = mount(ExportPanel, {
      props: {
        ...baseProps,
        modelValue: { choice: 'webm', quality: 'small' },
        exporting: true,
        progress: 0.42,
        etaMs: 12_000,
      },
      attachTo: document.body,
    });

    expect(wrapper.find('progress').attributes('value')).toBe('42');
    expect(wrapper.text()).toContain('42%');
    expect(wrapper.text()).toContain('About 12 s left');
    expect(wrapper.find('.choice-group').attributes('disabled')).toBeDefined();

    await wrapper
      .findAll('button')
      .find((btn) => btn.text() === 'Cancel')!
      .trigger('click');
    expect(wrapper.emitted('cancel')).toHaveLength(1);

    await wrapper.setProps({ exporting: false, done: true, progress: 1, etaMs: 0 });
    expect(wrapper.text()).toContain('Export complete.');

    const actionLabels = wrapper.findAll('.action-row button').map((btn) => btn.text());
    expect(actionLabels).toEqual(['Show in folder', 'Copy file', 'Send to']);

    await wrapper.findAll('.action-row button')[0]!.trigger('click');
    await wrapper.findAll('.action-row button')[1]!.trigger('click');
    await wrapper.findAll('.action-row button')[2]!.trigger('click');
    expect(wrapper.emitted('show-in-folder')).toHaveLength(1);
    expect(wrapper.emitted('copy-file')).toHaveLength(1);
    expect(wrapper.emitted('send-to')).toHaveLength(1);
  });

  it('shows Same as original for copy without sourceBytes, disables Export when duration is 0, and surfaces errors', async () => {
    wrapper = mount(ExportPanel, {
      props: {
        durationMs: 0,
        width: 1920,
        height: 1080,
        modelValue: { choice: 'copy', quality: 'balanced' },
        error: 'full',
      },
      attachTo: document.body,
    });

    expect(wrapper.text()).toContain('Same as original');
    expect(wrapper.find('button.export-btn').attributes('disabled')).toBeDefined();
    expect(wrapper.find('[role="alert"]').text()).toBe(describeExportError('full'));

    await wrapper.setProps({ error: 'cancelled' });
    expect(wrapper.find('[role="status"]').text()).toBe(describeExportError('cancelled'));
  });
});
