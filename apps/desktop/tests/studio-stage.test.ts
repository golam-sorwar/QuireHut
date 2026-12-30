import { mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, describe, expect, it } from 'vitest';
import {
  CAMERA_LAYOUTS,
  COVER_MODES,
  DEFAULT_COVER_MODE,
  STAGE_ASPECTS,
  activeOverlaysAt,
  cropRectForAspect,
  resolveCoverMode,
  transformCoverDuringZoom,
  type StageAspect,
  type TimedOverlay,
} from '@/capture/studio/stage';
import StagePanel from '@/capture/studio/StagePanel.vue';

let wrapper: VueWrapper | undefined;

afterEach(() => {
  wrapper?.unmount();
  wrapper = undefined;
  document.body.innerHTML = '';
});

describe('cropRectForAspect', () => {
  const aspects: StageAspect[] = ['original', 'wide', 'square', 'vertical'];
  const expectedRatios: Record<Exclude<StageAspect, 'original'>, number> = {
    wide: 16 / 9,
    square: 1,
    vertical: 9 / 16,
  };
  const sources = [
    { w: 1920, h: 1080 },
    { w: 1440, h: 1080 },
    { w: 1080, h: 1920 },
    { w: 1000, h: 1000 },
    { w: 3440, h: 1440 },
  ];
  const clicks = [
    { x: 0, y: 0 },
    { x: 0, y: 1 },
    { x: 1, y: 0 },
    { x: 1, y: 1 },
    { x: 0.5, y: 0.5 },
    { x: 0.12, y: 0.87 },
    { x: 0.91, y: 0.08 },
  ];

  it('keeps every click point inside the crop across all shapes and source sizes', () => {
    for (const src of sources) {
      for (const aspect of aspects) {
        for (const click of clicks) {
          const rect = cropRectForAspect(src.w, src.h, aspect, click.x, click.y);

          expect(rect.left).toBeGreaterThanOrEqual(0);
          expect(rect.top).toBeGreaterThanOrEqual(0);
          expect(rect.width).toBeGreaterThan(0);
          expect(rect.height).toBeGreaterThan(0);
          expect(rect.left + rect.width).toBeLessThanOrEqual(1 + 1e-9);
          expect(rect.top + rect.height).toBeLessThanOrEqual(1 + 1e-9);

          expect(click.x).toBeGreaterThanOrEqual(rect.left - 1e-9);
          expect(click.x).toBeLessThanOrEqual(rect.left + rect.width + 1e-9);
          expect(click.y).toBeGreaterThanOrEqual(rect.top - 1e-9);
          expect(click.y).toBeLessThanOrEqual(rect.top + rect.height + 1e-9);

          if (aspect === 'original') {
            expect(rect).toEqual({ left: 0, top: 0, width: 1, height: 1 });
          } else {
            const actualRatio = (rect.width * src.w) / (rect.height * src.h);
            expect(actualRatio).toBeCloseTo(expectedRatios[aspect], 5);
          }
        }
      }
    }
  });

  it('returns the full frame for invalid source dimensions', () => {
    expect(cropRectForAspect(0, 1080, 'square', 0.2, 0.8)).toEqual({ left: 0, top: 0, width: 1, height: 1 });
    expect(cropRectForAspect(1920, -10, 'vertical', 0.5, 0.5)).toEqual({ left: 0, top: 0, width: 1, height: 1 });
    expect(cropRectForAspect(Number.NaN, 1080, 'wide', 0.5, 0.5)).toEqual({ left: 0, top: 0, width: 1, height: 1 });
  });
});

describe('transformCoverDuringZoom', () => {
  it('keeps covers locked to their exact underlying source rectangle during zoom', () => {
    const cover = { x: 0.4, y: 0.35, w: 0.12, h: 0.08 };
    const identity = { left: 0, top: 0, width: 1, height: 1 };
    const identityResult = transformCoverDuringZoom(cover, identity);
    expect(identityResult).not.toBeNull();
    expect(identityResult!.x).toBeCloseTo(cover.x);
    expect(identityResult!.y).toBeCloseTo(cover.y);
    expect(identityResult!.w).toBeCloseTo(cover.w);
    expect(identityResult!.h).toBeCloseTo(cover.h);

    const zoom = { left: 0.25, top: 0.25, width: 0.5, height: 0.5 };
    const projected = transformCoverDuringZoom(cover, zoom);
    expect(projected).not.toBeNull();
    if (!projected) return;

    // Projecting viewport corners back into source space must recover the original cover bounds exactly.
    expect(zoom.left + projected.x * zoom.width).toBeCloseTo(cover.x, 8);
    expect(zoom.top + projected.y * zoom.height).toBeCloseTo(cover.y, 8);
    expect(zoom.left + (projected.x + projected.w) * zoom.width).toBeCloseTo(cover.x + cover.w, 8);
    expect(zoom.top + (projected.y + projected.h) * zoom.height).toBeCloseTo(cover.y + cover.h, 8);
  });

  it('clips partially visible covers to the zoomed viewport while keeping the visible portion locked', () => {
    const cover = { x: 0.2, y: 0.4, w: 0.2, h: 0.1 };
    const zoom = { left: 0.3, top: 0.25, width: 0.5, height: 0.5 };
    const projected = transformCoverDuringZoom(cover, zoom);
    expect(projected).not.toBeNull();
    if (!projected) return;

    expect(projected.x).toBeCloseTo(0, 8);
    expect(projected.y).toBeCloseTo(0.3, 8);
    expect(projected.w).toBeCloseTo(0.2, 8);
    expect(projected.h).toBeCloseTo(0.2, 8);

    // Visible portion [0.3, 0.4] x [0.4, 0.5] matches source space exactly.
    expect(zoom.left + projected.x * zoom.width).toBeCloseTo(0.3, 8);
    expect(zoom.left + (projected.x + projected.w) * zoom.width).toBeCloseTo(0.4, 8);
  });

  it('returns null only when the cover is completely outside the viewport or invalid', () => {
    const zoom = { left: 0.25, top: 0.25, width: 0.5, height: 0.5 };
    expect(transformCoverDuringZoom({ x: 0.05, y: 0.3, w: 0.15, h: 0.1 }, zoom)).toBeNull();
    expect(transformCoverDuringZoom({ x: 0.8, y: 0.3, w: 0.1, h: 0.1 }, zoom)).toBeNull();
    // Touching only an edge has zero visible overlap.
    expect(transformCoverDuringZoom({ x: 0.75, y: 0.3, w: 0.1, h: 0.1 }, zoom)).toBeNull();
    expect(transformCoverDuringZoom({ x: 0.3, y: 0.3, w: 0, h: 0.1 }, zoom)).toBeNull();
    expect(transformCoverDuringZoom({ x: 0.3, y: 0.3, w: 0.1, h: 0.1 }, { left: 0, top: 0, width: 0, height: 0.5 })).toBeNull();
  });
});

describe('overlays and cover defaults', () => {
  it('uses solid cover as the default mode and lists it first', () => {
    expect(DEFAULT_COVER_MODE).toBe('solid');
    expect(COVER_MODES[0]?.id).toBe('solid');
    expect(resolveCoverMode({})).toBe('solid');
    expect(resolveCoverMode({ mode: 'blur' })).toBe('blur');
    expect(resolveCoverMode({ mode: 'pixelate' })).toBe('pixelate');
  });

  it('filters overlays active at timeMs with half-open start/end bounds', () => {
    const overlays: TimedOverlay[] = [
      { id: 'cover-1', kind: 'cover', startMs: 1000, endMs: 3000, x: 0.1, y: 0.1, w: 0.2, h: 0.1 },
      { id: 'text-1', kind: 'text', startMs: 2000, endMs: 4000, x: 0.4, y: 0.2, w: 0.3, h: 0.1, text: 'Step 2' },
      { id: 'empty', kind: 'arrow', startMs: 2500, endMs: 2500, x: 0.2, y: 0.2, w: 0.1, h: 0.1 },
    ];

    expect(activeOverlaysAt(overlays, 999).map((o) => o.id)).toEqual([]);
    expect(activeOverlaysAt(overlays, 1000).map((o) => o.id)).toEqual(['cover-1']);
    expect(activeOverlaysAt(overlays, 2500).map((o) => o.id)).toEqual(['cover-1', 'text-1']);
    expect(activeOverlaysAt(overlays, 3000).map((o) => o.id)).toEqual(['text-1']);
    expect(activeOverlaysAt(overlays, 4000).map((o) => o.id)).toEqual([]);
    expect(activeOverlaysAt(overlays, Number.NaN)).toEqual([]);
  });

  it('exposes the expected layout and aspect options', () => {
    expect(CAMERA_LAYOUTS.map((l) => l.label)).toEqual(['Corner', 'Beside', 'Full', 'Hidden']);
    expect(STAGE_ASPECTS.map((a) => a.label)).toEqual(['Original', 'Wide 16:9', 'Square 1:1', 'Vertical 9:16']);
  });
});

describe('StagePanel.vue', () => {
  it('renders layout, aspect, solid-first cover, overlay and tool link controls without background removal', async () => {
    wrapper = mount(StagePanel, { attachTo: document.body });

    const fieldsets = wrapper.findAll('fieldset');
    const cameraLabels = fieldsets[0]!.findAll('.choice-label').map((node) => node.text());
    expect(cameraLabels).toEqual(['Corner', 'Beside', 'Full', 'Hidden']);

    const aspectLabels = fieldsets[1]!.findAll('.choice-label').map((node) => node.text());
    expect(aspectLabels).toEqual(['Original', 'Wide 16:9', 'Square 1:1', 'Vertical 9:16']);

    const coverLabels = fieldsets[2]!.findAll('.mode-label').map((node) => node.text());
    expect(coverLabels).toEqual(['Solid cover', 'Blur', 'Pixelate']);

    const solidRadio = fieldsets[2]!.find('input[value="solid"]').element as HTMLInputElement;
    expect(solidRadio.checked).toBe(true);

    // Camera background removal must never be offered.
    const text = wrapper.text();
    expect(text).not.toMatch(/remove.*background/i);
    expect(text).not.toMatch(/background.*remov/i);
    expect(text).not.toMatch(/virtual background/i);
    expect(text).not.toMatch(/chroma|green screen/i);

    await fieldsets[0]!.find('input[value="beside"]').setValue(true);
    expect(wrapper.emitted('update:cameraLayout')?.[0]).toEqual(['beside']);

    await fieldsets[1]!.find('input[value="vertical"]').setValue(true);
    expect(wrapper.emitted('update:aspect')?.[0]).toEqual(['vertical']);

    const findButton = (label: string) => wrapper!.findAll('button').find((btn) => btn.text() === label)!;

    await findButton('Add cover').trigger('click');
    await findButton('Add text').trigger('click');
    await findButton('Add arrow').trigger('click');
    expect(wrapper.emitted('add-overlay')).toEqual([[{ kind: 'cover', mode: 'solid' }], [{ kind: 'text' }], [{ kind: 'arrow' }]]);

    await findButton('Add subtitle file').trigger('click');
    await findButton('Music & joining').trigger('click');
    expect(wrapper.emitted('import-subtitles')).toHaveLength(1);
    expect(wrapper.emitted('open-video-tools')).toHaveLength(1);
  });

  it('disables camera layouts when there is no camera track and respects updated cover mode', async () => {
    wrapper = mount(StagePanel, {
      props: { hasCamera: false, coverMode: 'pixelate' },
      attachTo: document.body,
    });

    const fieldsets = wrapper.findAll('fieldset');
    expect(fieldsets[0]!.attributes('disabled')).toBeDefined();
    expect(wrapper.text()).toContain('No camera track in this recording.');

    await wrapper
      .findAll('button')
      .find((btn) => btn.text() === 'Add cover')!
      .trigger('click');
    expect(wrapper.emitted('add-overlay')?.[0]).toEqual([{ kind: 'cover', mode: 'pixelate' }]);
  });
});
