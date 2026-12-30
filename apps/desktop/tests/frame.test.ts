import { mount } from '@vue/test-utils';
import { describe, expect, it } from 'vitest';
import {
  BUILTIN_FRAME_PRESETS,
  computeFrameCanvasSize,
  DEFAULT_FRAME_CONFIG,
  estimateAroundColour,
  FRAME_PRESETS_STORAGE_KEY,
  layoutCaptures,
  loadFramePresets,
  MAX_FRAME_PRESETS,
  saveFramePresets,
  toFrameOperation,
  type FrameConfig,
  type FramePreset,
  type StorageLike,
} from '@/capture/frame/frame';
import FramePanel from '@/capture/frame/FramePanel.vue';

function memoryStorage(initial: Record<string, string> = {}): StorageLike & { data: Map<string, string> } {
  const data = new Map(Object.entries(initial));
  return {
    data,
    getItem(key) {
      return data.get(key) ?? null;
    },
    setItem(key, value) {
      data.set(key, value);
    },
  };
}

function makeImage(width: number, height: number, fill: [number, number, number, number]): Uint8ClampedArray {
  const out = new Uint8ClampedArray(width * height * 4);
  for (let i = 0; i < width * height; i += 1) {
    out[i * 4] = fill[0];
    out[i * 4 + 1] = fill[1];
    out[i * 4 + 2] = fill[2];
    out[i * 4 + 3] = fill[3];
  }
  return out;
}

function setPixel(buf: Uint8ClampedArray, width: number, x: number, y: number, rgba: [number, number, number, number]) {
  const i = (y * width + x) * 4;
  buf[i] = rgba[0];
  buf[i + 1] = rgba[1];
  buf[i + 2] = rgba[2];
  buf[i + 3] = rgba[3];
}

describe('computeFrameCanvasSize', () => {
  it('adds padding measured from the shorter side on all four edges', () => {
    expect(computeFrameCanvasSize(400, 200, 0.1)).toEqual({ width: 440, height: 240, padPx: 20 });
    expect(computeFrameCanvasSize(100, 300, 0.05)).toEqual({ width: 110, height: 310, padPx: 5 });
    expect(computeFrameCanvasSize(120, 80, 0)).toEqual({ width: 120, height: 80, padPx: 0 });
  });

  it('clamps padding and handles empty dimensions safely', () => {
    expect(computeFrameCanvasSize(100, 100, 2)).toEqual({ width: 300, height: 300, padPx: 100 });
    expect(computeFrameCanvasSize(100, 100, -0.5)).toEqual({ width: 100, height: 100, padPx: 0 });
    expect(computeFrameCanvasSize(0, 100, 0.1)).toEqual({ width: 0, height: 0, padPx: 0 });
  });
});

describe('toFrameOperation', () => {
  it('emits exact Operation::Frame payloads for colour, gradient and picture backgrounds', () => {
    expect(
      toFrameOperation({
        ...DEFAULT_FRAME_CONFIG,
        bgKind: 'colour',
        colour: '#ABC',
        padding: 0.1,
        corner: 0.04,
        shadow: true,
        shape: 'rectangle',
      }),
    ).toEqual({
      op: 'frame',
      background: '#aabbcc',
      padding: 0.1,
      corner: 0.04,
      shadow: true,
      shape: 'rectangle',
    });

    expect(
      toFrameOperation({
        ...DEFAULT_FRAME_CONFIG,
        bgKind: 'gradient',
        gradient: ['#112233', '#DDEEFF'],
        padding: 0.08,
        corner: 0.25,
        shadow: false,
        shape: 'ellipse',
      }),
    ).toEqual({
      op: 'frame',
      background: ['#112233', '#ddeeff'],
      padding: 0.08,
      corner: 0.25,
      shadow: false,
      shape: 'ellipse',
    });

    expect(
      toFrameOperation({
        ...DEFAULT_FRAME_CONFIG,
        bgKind: 'picture',
        backgroundInput: 2,
      }),
    ).toEqual({
      op: 'frame',
      background: 2,
      padding: 0.05,
      corner: 0,
      shadow: false,
      shape: 'rectangle',
    });
  });

  it('falls back to the solid colour when picture input is missing or out of range', () => {
    expect(
      toFrameOperation({
        ...DEFAULT_FRAME_CONFIG,
        bgKind: 'picture',
        colour: '#123456',
        backgroundInput: 999,
      }),
    ).toMatchObject({ op: 'frame', background: '#123456' });
  });
});

describe('layoutCaptures', () => {
  const four = [
    { id: 'a', width: 100, height: 60 },
    { id: 'b', width: 160, height: 120 },
    { id: 'c', width: 80, height: 100 },
    { id: 'd', width: 140, height: 80 },
  ];

  it('places 4 differently sized captures beside one another without overlap', () => {
    const result = layoutCaptures(four, 'beside', 10);
    expect(result.width).toBe(100 + 10 + 160 + 10 + 80 + 10 + 140);
    expect(result.height).toBe(120);
    expect(result.placements).toEqual([
      { id: 'a', rect: { x: 0, y: 30, width: 100, height: 60 } },
      { id: 'b', rect: { x: 110, y: 0, width: 160, height: 120 } },
      { id: 'c', rect: { x: 280, y: 10, width: 80, height: 100 } },
      { id: 'd', rect: { x: 370, y: 20, width: 140, height: 80 } },
    ]);
  });

  it('places 4 differently sized captures below one another without overlap', () => {
    const result = layoutCaptures(four, 'below', 12);
    expect(result.width).toBe(160);
    expect(result.height).toBe(60 + 12 + 120 + 12 + 100 + 12 + 80);
    expect(result.placements).toEqual([
      { id: 'a', rect: { x: 30, y: 0, width: 100, height: 60 } },
      { id: 'b', rect: { x: 0, y: 72, width: 160, height: 120 } },
      { id: 'c', rect: { x: 40, y: 204, width: 80, height: 100 } },
      { id: 'd', rect: { x: 10, y: 316, width: 140, height: 80 } },
    ]);
  });

  it('supports free placement and shifts negative coordinates inside the canvas', () => {
    const placed = layoutCaptures(
      [
        { id: 'a', width: 100, height: 60, x: -20, y: 10 },
        { id: 'b', width: 160, height: 120, x: 140, y: 30 },
        { id: 'c', width: 80, height: 100 },
        { id: 'd', width: 140, height: 80, x: 40, y: -15 },
      ],
      'free',
      10,
    );
    expect(placed.placements.every((p) => p.rect.x >= 0 && p.rect.y >= 0)).toBe(true);
    expect(placed.placements[0]?.rect).toEqual({ x: 0, y: 25, width: 100, height: 60 });
    expect(placed.placements[1]?.rect).toEqual({ x: 160, y: 45, width: 160, height: 120 });
    expect(placed.placements[2]?.rect).toEqual({ x: 330, y: 15, width: 80, height: 100 });
    expect(placed.placements[3]?.rect).toEqual({ x: 60, y: 0, width: 140, height: 80 });
    expect(placed.width).toBe(410);
    expect(placed.height).toBe(165);
  });

  it('returns an empty canvas when given no captures', () => {
    expect(layoutCaptures([], 'beside', 16)).toEqual({ width: 0, height: 0, placements: [] });
  });
});

describe('estimateAroundColour', () => {
  it('samples the ring outside a central area and ignores interior pixels', () => {
    const img = makeImage(10, 10, [40, 80, 120, 255]);
    for (let y = 3; y < 7; y += 1) {
      for (let x = 3; x < 7; x += 1) {
        setPixel(img, 10, x, y, [255, 0, 0, 255]);
      }
    }
    expect(estimateAroundColour(img, 10, 10, { x: 3, y: 3, width: 4, height: 4 })).toBe('#285078');
  });

  it('clamps cleanly at the image edge and never throws on degenerate inputs', () => {
    const img = makeImage(4, 4, [20, 40, 60, 255]);
    setPixel(img, 4, 0, 0, [255, 255, 255, 255]);
    setPixel(img, 4, 1, 0, [255, 255, 255, 255]);
    setPixel(img, 4, 0, 1, [255, 255, 255, 255]);
    setPixel(img, 4, 1, 1, [255, 255, 255, 255]);
    expect(estimateAroundColour(img, 4, 4, { x: 0, y: 0, width: 2, height: 2 })).toBe('#14283c');
    expect(estimateAroundColour(img, 4, 4, { x: 0, y: 0, width: 4, height: 4 })).toBe('#ffffff');
    expect(estimateAroundColour(new Uint8Array(4), 4, 4, { x: 0, y: 0, width: 2, height: 2 })).toBe('#ffffff');
  });
});

describe('frame preset storage', () => {
  it('saves and reloads presets across a simulated restart', () => {
    const store = memoryStorage();
    const saved: FramePreset[] = [
      { id: 'p1', name: 'Soft look', config: { ...DEFAULT_FRAME_CONFIG, bgKind: 'gradient', shadow: true } },
    ];
    expect(saveFramePresets(store, saved)).toBe(true);

    const afterRestart = memoryStorage({ [FRAME_PRESETS_STORAGE_KEY]: store.data.get(FRAME_PRESETS_STORAGE_KEY) ?? '' });
    expect(loadFramePresets(afterRestart)).toEqual(saved);
  });

  it('falls back safely when storage is corrupted, oversized, or unavailable', () => {
    expect(loadFramePresets(memoryStorage({ [FRAME_PRESETS_STORAGE_KEY]: '{not json' }))).toEqual([]);
    expect(loadFramePresets(memoryStorage({ [FRAME_PRESETS_STORAGE_KEY]: '{"a":1}' }))).toEqual([]);
    expect(loadFramePresets(null)).toEqual([]);
    expect(saveFramePresets(null, BUILTIN_FRAME_PRESETS)).toBe(false);

    const noisy = Array.from({ length: MAX_FRAME_PRESETS + 10 }, (_, i) => ({
      id: `id-${i}`,
      name: `Preset ${i}`,
      config: { bgKind: 'colour', colour: 'not-a-colour', padding: 5, corner: -1, gap: 9999 },
    }));
    noisy.unshift({ id: ' ', name: 'Bad', config: {} as never });
    const store = memoryStorage({ [FRAME_PRESETS_STORAGE_KEY]: JSON.stringify(noisy) });
    const loaded = loadFramePresets(store);
    expect(loaded).toHaveLength(MAX_FRAME_PRESETS);
    expect(loaded[0]?.config).toMatchObject({ colour: '#ffffff', padding: 1, corner: 0, gap: 512 });

    const broken: StorageLike = {
      getItem: () => {
        throw new Error('blocked');
      },
      setItem: () => {
        throw new Error('quota');
      },
    };
    expect(loadFramePresets(broken)).toEqual([]);
    expect(saveFramePresets(broken, BUILTIN_FRAME_PRESETS)).toBe(false);
  });
});

describe('FramePanel.vue', () => {
  it('emits updated FrameConfig for background kind, shape, layout and shadow changes', async () => {
    const model: FrameConfig = { ...DEFAULT_FRAME_CONFIG, gradient: ['#e3f0ea', '#d6e4f0'] };
    const wrapper = mount(FramePanel, {
      props: { modelValue: model, presets: BUILTIN_FRAME_PRESETS, canSampleFill: true },
    });

    await wrapper.get('button[aria-label="Two soft colours"]').trigger('click');
    await wrapper.get('button[aria-label="Ellipse"]').trigger('click');
    await wrapper.get('button[aria-label="Below"]').trigger('click');
    await wrapper.get('button[role="switch"]').trigger('click');

    const updates = wrapper.emitted('update:modelValue') as [FrameConfig][] | undefined;
    expect(updates?.[0]?.[0].bgKind).toBe('gradient');
    expect(updates?.[1]?.[0].shape).toBe('ellipse');
    expect(updates?.[2]?.[0].layout).toBe('below');
    expect(updates?.[3]?.[0].shadow).toBe(true);

    await wrapper.get('[data-testid="frame-cover-around"]').trigger('click');
    expect(wrapper.emitted('cover-with-around')).toHaveLength(1);
    wrapper.unmount();
  });

  it('handles picture choice, disabled fill action, and preset save/apply/delete', async () => {
    const wrapper = mount(FramePanel, {
      props: {
        modelValue: { ...DEFAULT_FRAME_CONFIG, bgKind: 'picture', gradient: ['#e3f0ea', '#d6e4f0'] },
        presets: [BUILTIN_FRAME_PRESETS[0]!],
        canSampleFill: false,
      },
    });

    const coverBtn = wrapper.get('[data-testid="frame-cover-around"]');
    expect(coverBtn.attributes('disabled')).toBeDefined();

    await wrapper.get('[data-testid="frame-pick-picture"]').trigger('click');
    expect(wrapper.emitted('pick-picture')).toHaveLength(1);

    const input = wrapper.get('[data-testid="frame-preset-name"]');
    await input.setValue('  Workshop look  ');
    await wrapper.get('form.preset-form').trigger('submit');
    expect(wrapper.emitted('save-preset')).toEqual([['Workshop look']]);
    expect((input.element as HTMLInputElement).value).toBe('');

    await wrapper.get('[data-testid="frame-apply-builtin-clean"]').trigger('click');
    expect(wrapper.emitted('apply-preset')?.[0]).toEqual([BUILTIN_FRAME_PRESETS[0]]);

    await wrapper.get('[data-testid="frame-delete-builtin-clean"]').trigger('click');
    expect(wrapper.emitted('delete-preset')).toEqual([['builtin-clean']]);
    wrapper.unmount();
  });
});
