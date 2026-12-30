import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { HANDLES, clampRect, formatRealSize, moveRect, rectFromDrag, resizeRect, toRealPixels } from '@/capture/overlay/area';
import OverlayWindow from '@/capture/overlay/OverlayWindow.vue';

const doneMock = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  nativeOverlayDone: doneMock,
}));

const bounds = { width: 800, height: 600 };

describe('overlay area geometry', () => {
  it('builds a clamped rectangle when dragged in all four directions', () => {
    expect(rectFromDrag(100, 120, 260, 220, bounds)).toEqual({ x: 100, y: 120, width: 160, height: 100 });
    expect(rectFromDrag(260, 120, 100, 220, bounds)).toEqual({ x: 100, y: 120, width: 160, height: 100 });
    expect(rectFromDrag(100, 220, 260, 120, bounds)).toEqual({ x: 100, y: 120, width: 160, height: 100 });
    expect(rectFromDrag(260, 220, 100, 120, bounds)).toEqual({ x: 100, y: 120, width: 160, height: 100 });
    expect(rectFromDrag(-40, -20, 900, 700, bounds)).toEqual({ x: 0, y: 0, width: 800, height: 600 });
  });

  it('moves a rectangle while keeping its size inside the screen bounds', () => {
    const start = { x: 100, y: 80, width: 200, height: 150 };
    expect(moveRect(start, 40, -20, bounds)).toEqual({ x: 140, y: 60, width: 200, height: 150 });
    expect(moveRect(start, -500, -500, bounds)).toEqual({ x: 0, y: 0, width: 200, height: 150 });
    expect(moveRect(start, 900, 900, bounds)).toEqual({ x: 600, y: 450, width: 200, height: 150 });
  });

  it('resizes accurately from every one of the eight handles', () => {
    const start = { x: 100, y: 100, width: 200, height: 150 };
    expect(resizeRect(start, 'n', 0, -20, bounds)).toEqual({ x: 100, y: 80, width: 200, height: 170 });
    expect(resizeRect(start, 's', 0, 30, bounds)).toEqual({ x: 100, y: 100, width: 200, height: 180 });
    expect(resizeRect(start, 'e', 50, 0, bounds)).toEqual({ x: 100, y: 100, width: 250, height: 150 });
    expect(resizeRect(start, 'w', -30, 0, bounds)).toEqual({ x: 70, y: 100, width: 230, height: 150 });
    expect(resizeRect(start, 'nw', -10, -20, bounds)).toEqual({ x: 90, y: 80, width: 210, height: 170 });
    expect(resizeRect(start, 'ne', 40, -20, bounds)).toEqual({ x: 100, y: 80, width: 240, height: 170 });
    expect(resizeRect(start, 'se', 40, 25, bounds)).toEqual({ x: 100, y: 100, width: 240, height: 175 });
    expect(resizeRect(start, 'sw', -15, 25, bounds)).toEqual({ x: 85, y: 100, width: 215, height: 175 });
    // Dragging a handle past the opposite edge flips the rectangle cleanly.
    expect(resizeRect(start, 'w', 250, 0, bounds)).toEqual({ x: 300, y: 100, width: 50, height: 150 });
    expect(HANDLES).toHaveLength(8);
  });

  it('clamps non-finite and negative dimensions safely', () => {
    expect(clampRect({ x: Number.NaN, y: 10, width: 50, height: -20 }, bounds)).toEqual({
      x: 0,
      y: 0,
      width: 50,
      height: 10,
    });
  });

  it('converts CSS coordinates to real physical pixels at scales 1, 1.5, and 2', () => {
    const rect = { x: 100, y: 50, width: 200, height: 120 };
    expect(toRealPixels(rect, 1)).toEqual({ x: 100, y: 50, width: 200, height: 120 });
    expect(toRealPixels(rect, 1.5)).toEqual({ x: 150, y: 75, width: 300, height: 180 });
    expect(toRealPixels(rect, 2, 1920, 0)).toEqual({ x: 2120, y: 100, width: 400, height: 240 });

    expect(formatRealSize(rect, 1)).toBe('200 × 120 px');
    expect(formatRealSize(rect, 1.5)).toBe('300 × 180 px');
    expect(formatRealSize(rect, 2)).toBe('400 × 240 px');
  });
});

describe('OverlayWindow', () => {
  let wrapper: VueWrapper | undefined;

  function firePointer(el: Element, type: string, x: number, y: number, pointerId = 1) {
    const event = new Event(type, { bubbles: true, cancelable: true }) as PointerEvent;
    Object.defineProperties(event, {
      clientX: { value: x },
      clientY: { value: y },
      button: { value: 0 },
      pointerId: { value: pointerId },
    });
    el.dispatchEvent(event);
  }

  beforeEach(() => {
    doneMock.mockReset().mockResolvedValue(undefined);
    window.history.replaceState(
      null,
      '',
      '/?window=capture-overlay&token=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa&mode=area&scale=1.5&originX=150&originY=0&w=1200&h=900',
    );
  });

  afterEach(() => {
    wrapper?.unmount();
    wrapper = undefined;
    document.body.innerHTML = '';
  });

  it('cancels on Escape without sending an area', async () => {
    wrapper = mount(OverlayWindow, { attachTo: document.body });
    await flushPromises();

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
    await flushPromises();

    expect(doneMock).toHaveBeenCalledTimes(1);
    expect(doneMock).toHaveBeenCalledWith({
      token: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
      cancel: true,
    });
  });

  it('draws a selection, shows the real pixel size, moves it, and confirms on Enter', async () => {
    wrapper = mount(OverlayWindow, { attachTo: document.body });
    await flushPromises();

    const root = wrapper.get('.overlay-root').element;
    expect(wrapper.get('.overlay-still').attributes('src')).toBe('/ffmedia/still/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa');

    firePointer(root, 'pointerdown', 100, 80);
    firePointer(root, 'pointermove', 300, 200);
    firePointer(root, 'pointerup', 300, 200);
    await flushPromises();

    // 200×120 CSS px at 1.5x scale => 300×180 real px.
    expect(wrapper.get('.overlay-size').text()).toBe('300 × 180 px');
    expect(wrapper.findAll('.overlay-handle')).toHaveLength(8);

    const selection = wrapper.get('.overlay-selection').element;
    firePointer(selection, 'pointerdown', 150, 120);
    firePointer(root, 'pointermove', 170, 130);
    firePointer(root, 'pointerup', 170, 130);
    await flushPromises();

    // Moved by (+20, +10) CSS => (120, 90) CSS => (180, 135) + originX 150 => (330, 135) real px.
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
    await flushPromises();

    expect(doneMock).toHaveBeenCalledTimes(1);
    expect(doneMock).toHaveBeenCalledWith({
      token: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
      area: { x: 330, y: 135, w: 300, h: 180 },
      cancel: false,
    });
  });
});
