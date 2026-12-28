import { mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import TileSurface from '@/components/TileSurface.vue';
import { draw } from '@/lib/bridge';
import { forgetAll, tile } from '@/lib/tiles';

vi.mock('@/lib/bridge', () => ({ draw: vi.fn() }));

const pixels = () => ({ width: 1, height: 1, data: new Uint8ClampedArray(4), full: [1, 1] as [number, number], warnings: [] });
let intersect: (visible: boolean) => void;

function sheet() {
  const root = document.createElement('div');
  root.getBoundingClientRect = () => new DOMRect(0, 0, 400, 300);
  const wrapper = mount(TileSurface, {
    props: { root, session: 'read', version: 1, page: 74, width: 400, height: 2200, zoom: 1, label: 'Page 75' },
  });
  let offset = 0;
  wrapper.element.getBoundingClientRect = () => new DOMRect(0, -offset, 400, 2200);
  intersect(true);
  return {
    wrapper,
    scroll(y: number) {
      offset = y;
      root.dispatchEvent(new Event('scroll'));
    },
  };
}

describe('scrolling a long PDF', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.stubGlobal(
      'IntersectionObserver',
      class {
        constructor(cb: (entries: { isIntersecting: boolean }[]) => void) {
          intersect = (isIntersecting) => cb([{ isIntersecting }]);
        }
        observe() {}
        disconnect() {}
      },
    );
    vi.stubGlobal('ImageData', class {});
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
    vi.mocked(draw).mockReset().mockResolvedValue(pixels());
  });
  afterEach(() => {
    forgetAll();
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it('paints newly visible rows before a continuous stream of scroll events ends', async () => {
    const { wrapper, scroll } = sheet();
    try {
      await vi.advanceTimersByTimeAsync(1);
      expect(wrapper.findAll('canvas')).toHaveLength(1);
      for (let i = 1; i <= 20; i++) {
        scroll(i * 42);
        await vi.advanceTimersByTimeAsync(16);
      }
      expect(vi.mocked(draw).mock.calls).toMatchObject([0, 512, 1024].map((y) => ['tile', { page: 74, y }]));
      expect(wrapper.findAll('canvas')).toHaveLength(2);
      intersect(false);
      scroll(1500);
      await vi.advanceTimersByTimeAsync(100);
      expect(draw).toHaveBeenCalledTimes(3);
      expect(wrapper.findAll('canvas')).toHaveLength(0);
    } finally {
      wrapper.unmount();
    }
  });

  it('keeps an overlapping draw in flight as another row enters the viewport', async () => {
    let finish!: (data: ReturnType<typeof pixels>) => void;
    vi.mocked(draw).mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finish = resolve;
        }),
    );
    const { wrapper, scroll } = sheet();
    try {
      await vi.advanceTimersByTimeAsync(1);
      scroll(120);
      await vi.advanceTimersByTimeAsync(60);
      finish(pixels());
      await vi.advanceTimersByTimeAsync(1);
      expect(draw).toHaveBeenCalledTimes(2);
      expect(wrapper.findAll('canvas')).toHaveLength(2);
    } finally {
      wrapper.unmount();
    }
  });

  it('discards a late reply when its page is no longer wanted', async () => {
    const ask = { session: 's', version: 1, page: 74, scale: 1, x: 0, y: 0, w: 1, h: 1 };
    let wanted = true;
    const pending = tile(ask, () => wanted);
    wanted = false;
    expect(await pending).toBeNull();
    expect(await tile(ask, () => true)).not.toBeNull();
    expect(draw).toHaveBeenCalledTimes(2);
  });
});
