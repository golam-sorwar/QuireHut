import { mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { PointerSample } from '@/capture/studio/motion';
import StudioView, { type StudioPlan } from '@/capture/studio/StudioView.vue';

let wrapper: VueWrapper | undefined;

afterEach(() => {
  wrapper?.unmount();
  wrapper = undefined;
  document.body.innerHTML = '';
  vi.restoreAllMocks();
});

const SAMPLE_POINTER: PointerSample[] = [
  { tMs: 0, x: 0.2, y: 0.2 },
  { tMs: 1500, x: 0.7, y: 0.4, click: true },
  { tMs: 4000, x: 0.3, y: 0.6, click: true },
  { tMs: 8000, x: 0.5, y: 0.5 },
];

function buttonByText(root: VueWrapper, label: string) {
  const match = root.findAll('button').find((btn) => btn.text() === label);
  if (!match) {
    throw new Error(`Button "${label}" not found`);
  }
  return match;
}

describe('StudioView.vue', () => {
  it('mounts cleanly with an initial plan even when canvas 2D context is unavailable', () => {
    const initialPlan: Partial<StudioPlan> = {
      trimStartMs: 500,
      trimEndMs: 9000,
      speed: 1.5,
      cuts: [{ startMs: 2000, endMs: 3000 }],
      zoomsEnabled: true,
      zooms: [{ id: 'z1', startMs: 1000, endMs: 2000, cx: 0.5, cy: 0.5, scale: 2.0 }],
    };

    wrapper = mount(StudioView, {
      props: {
        title: 'Demo take',
        durationMs: 10_000,
        width: 1920,
        height: 1080,
        samples: SAMPLE_POINTER,
        hasPointerTrack: true,
        hasKeyTrack: true,
        initialPlan,
      },
      attachTo: document.body,
    });

    expect(wrapper.text()).toContain('Demo take');
    expect(wrapper.find('canvas').exists()).toBe(true);
    expect(wrapper.text()).toContain('1.5×');
    expect(wrapper.findAll('.zoom-block')).toHaveLength(1);
    expect(wrapper.find('[data-testid="pointer-controls"]').exists()).toBe(true);
    expect(wrapper.find('[data-testid="key-controls"]').exists()).toBe(true);
  });

  it('saves plan on each edit and restores the exact same plan on reopen', async () => {
    let savedPlan: StudioPlan | undefined;
    const savePlan = vi.fn((plan: StudioPlan) => {
      savedPlan = structuredClone(plan);
    });

    wrapper = mount(StudioView, {
      props: {
        title: 'Walkthrough',
        durationMs: 10_000,
        width: 1280,
        height: 720,
        samples: SAMPLE_POINTER,
        hasPointerTrack: true,
        savePlan,
      },
      attachTo: document.body,
    });

    await buttonByText(wrapper, '2×').trigger('click');
    await buttonByText(wrapper, 'Auto zooms').trigger('click');
    await buttonByText(wrapper, 'Cut').trigger('click');

    expect(savePlan).toHaveBeenCalledTimes(3);
    const emitted = wrapper.emitted('save-plan');
    expect(emitted).toHaveLength(3);
    expect(savedPlan).toBeDefined();
    expect(savedPlan?.speed).toBe(2);
    expect(savedPlan?.zooms.length).toBeGreaterThan(0);
    expect(savedPlan?.cuts.length).toBe(1);

    if (!savedPlan) {
      throw new Error('Expected savedPlan to be defined');
    }
    const snapshotBeforeClose = structuredClone(savedPlan);
    await buttonByText(wrapper, 'Close').trigger('click');
    expect(wrapper.emitted('close')).toHaveLength(1);
    wrapper.unmount();

    wrapper = mount(StudioView, {
      props: {
        title: 'Walkthrough',
        durationMs: 10_000,
        width: 1280,
        height: 720,
        samples: SAMPLE_POINTER,
        hasPointerTrack: true,
        initialPlan: snapshotBeforeClose,
      },
      attachTo: document.body,
    });

    expect(wrapper.findAll('.zoom-block')).toHaveLength(snapshotBeforeClose.zooms.length);
    expect(wrapper.findAll('.cut-block')).toHaveLength(1);
    expect(wrapper.text()).toContain('2×');
  });

  it('supports undo and redo across edits', async () => {
    wrapper = mount(StudioView, {
      props: {
        durationMs: 10_000,
        width: 1280,
        height: 720,
        samples: SAMPLE_POINTER,
        hasPointerTrack: true,
      },
      attachTo: document.body,
    });

    const undoBtn = buttonByText(wrapper, 'Undo');
    const redoBtn = buttonByText(wrapper, 'Redo');
    expect(undoBtn.attributes('disabled')).toBeDefined();
    expect(redoBtn.attributes('disabled')).toBeDefined();

    await buttonByText(wrapper, 'Auto zooms').trigger('click');
    const zoomCount = wrapper.findAll('.zoom-block').length;
    expect(zoomCount).toBeGreaterThan(0);
    expect(undoBtn.attributes('disabled')).toBeUndefined();

    await buttonByText(wrapper, 'Cut').trigger('click');
    expect(wrapper.findAll('.cut-block')).toHaveLength(1);

    await undoBtn.trigger('click');
    expect(wrapper.findAll('.cut-block')).toHaveLength(0);
    expect(wrapper.findAll('.zoom-block')).toHaveLength(zoomCount);
    expect(redoBtn.attributes('disabled')).toBeUndefined();

    await undoBtn.trigger('click');
    expect(wrapper.findAll('.zoom-block')).toHaveLength(0);

    await redoBtn.trigger('click');
    expect(wrapper.findAll('.zoom-block')).toHaveLength(zoomCount);
  });

  it('hides pointer and keystroke controls for external videos with no pointer track', () => {
    wrapper = mount(StudioView, {
      props: {
        title: 'External clip',
        durationMs: 8_000,
        width: 1920,
        height: 1080,
        hasPointerTrack: false,
        hasKeyTrack: false,
      },
      attachTo: document.body,
    });

    expect(wrapper.find('[data-testid="pointer-controls"]').exists()).toBe(false);
    expect(wrapper.find('[data-testid="key-controls"]').exists()).toBe(false);
    expect(buttonByText(wrapper, 'Auto zooms').attributes('disabled')).toBeDefined();
    expect(wrapper.find('[role="tab"]').text()).toBe('Zooms');
  });

  it('handles Space, ArrowRight and Ctrl+Z keyboard shortcuts', async () => {
    wrapper = mount(StudioView, {
      props: {
        durationMs: 10_000,
        width: 1280,
        height: 720,
        samples: SAMPLE_POINTER,
        hasPointerTrack: true,
      },
      attachTo: document.body,
    });

    const playBtn = buttonByText(wrapper, 'Play');
    expect(playBtn.text()).toBe('Play');

    window.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', cancelable: true }));
    await wrapper.vm.$nextTick();
    expect(buttonByText(wrapper, 'Pause').attributes('aria-pressed')).toBe('true');

    window.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', cancelable: true }));
    await wrapper.vm.$nextTick();
    expect(buttonByText(wrapper, 'Play').attributes('aria-pressed')).toBe('false');

    const range = wrapper.find<HTMLInputElement>('.timeline-range');
    expect(Number(range.element.value)).toBe(0);

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', cancelable: true }));
    await wrapper.vm.$nextTick();
    expect(Number(range.element.value)).toBeGreaterThan(0);

    await buttonByText(wrapper, '2×').trigger('click');
    expect(wrapper.text()).toContain('Output 0:05.0');

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'z', ctrlKey: true, cancelable: true }));
    await wrapper.vm.$nextTick();
    expect(wrapper.text()).toContain('Output 0:10.0');

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Z', ctrlKey: true, shiftKey: true, cancelable: true }));
    await wrapper.vm.$nextTick();
    expect(wrapper.text()).toContain('Output 0:05.0');
  });

  it('switches the single side panel to Export and emits export payload', async () => {
    wrapper = mount(StudioView, {
      props: {
        title: 'Export test',
        durationMs: 10_000,
        width: 1920,
        height: 1080,
        samples: SAMPLE_POINTER,
        hasPointerTrack: true,
      },
      attachTo: document.body,
    });

    expect(wrapper.find('.inspector-panel').exists()).toBe(true);
    expect(wrapper.find('.export-panel').exists()).toBe(false);

    await buttonByText(wrapper, 'Export').trigger('click');
    expect(wrapper.find('.inspector-panel').exists()).toBe(false);
    expect(wrapper.find('.export-panel').exists()).toBe(true);

    await wrapper.find('.export-btn').trigger('click');
    const exported = wrapper.emitted('export');
    expect(exported).toHaveLength(1);
    const payload = exported?.[0]?.[0] as { plan: StudioPlan; options: { choice: string; quality: string } } | undefined;
    expect(payload?.options.choice).toBe('copy');
    expect(payload?.plan.exportOptions.choice).toBe('copy');
  });
});
