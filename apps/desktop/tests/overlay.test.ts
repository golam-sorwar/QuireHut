import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { HANDLES, clampRect, formatRealSize, moveRect, rectFromDrag, resizeRect, toRealPixels } from '@/capture/overlay/area';
import {
  MAGNIFIER_GRID,
  OVERLAY_STORAGE_KEY,
  applyExactSize,
  constrainSquare,
  loadOverlayState,
  nudgeRect,
  parseExactSize,
  pixelHex,
  rememberOverlayState,
  sampleGrid,
  snapRect,
  type StorageLike,
} from '@/capture/overlay/controls';
import OverlayWindow from '@/capture/overlay/OverlayWindow.vue';

const doneMock = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  nativeOverlayDone: doneMock,
}));

const bounds = { width: 800, height: 600 };

function memoryStorage(initial: Record<string, string> = {}): StorageLike & { data: Map<string, string> } {
  const data = new Map<string, string>(Object.entries(initial));
  return {
    data,
    getItem: (key) => data.get(key) ?? null,
    setItem: (key, value) => {
      data.set(key, value);
    },
  };
}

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

describe('overlay controls', () => {
  it('snaps to screen edges unless Alt is held', () => {
    expect(snapRect({ x: 4, y: 516, width: 100, height: 80 }, bounds)).toEqual({
      rect: { x: 0, y: 520, width: 100, height: 80 },
      snappedX: 0,
      snappedY: 600,
    });
    expect(snapRect({ x: 4, y: 516, width: 100, height: 80 }, bounds, 8, true)).toEqual({
      rect: { x: 4, y: 516, width: 100, height: 80 },
      snappedX: null,
      snappedY: null,
    });
  });

  it('constrains Shift drags to a square inside screen bounds', () => {
    expect(constrainSquare(100, 100, 220, 160, bounds)).toEqual({ x: 100, y: 100, width: 120, height: 120 });
    expect(constrainSquare(200, 200, 120, 150, bounds)).toEqual({ x: 120, y: 120, width: 80, height: 80 });
    // Clamped so it never overflows the bottom edge.
    expect(constrainSquare(100, 500, 350, 590, bounds)).toEqual({ x: 100, y: 500, width: 100, height: 100 });
  });

  it('nudges selections by 1 px on Arrow keys and 10 px with Shift', () => {
    const start = { x: 10, y: 10, width: 100, height: 80 };
    expect(nudgeRect(start, 'ArrowRight', false, bounds)).toEqual({ x: 11, y: 10, width: 100, height: 80 });
    expect(nudgeRect(start, 'ArrowDown', true, bounds)).toEqual({ x: 10, y: 20, width: 100, height: 80 });
    expect(nudgeRect(start, 'ArrowLeft', true, bounds)).toEqual({ x: 0, y: 10, width: 100, height: 80 });
    expect(nudgeRect(start, 'ArrowUp', true, bounds)).toEqual({ x: 10, y: 0, width: 100, height: 80 });
    expect(nudgeRect(start, 'a', false, bounds)).toBeNull();
  });

  it('parses exact dimensions and clamps applied sizes to bounds', () => {
    expect(parseExactSize('800x600')).toEqual({ width: 800, height: 600 });
    expect(parseExactSize('800×600')).toEqual({ width: 800, height: 600 });
    expect(parseExactSize(' 800 x 600 ')).toEqual({ width: 800, height: 600 });
    expect(parseExactSize('800, 600')).toEqual({ width: 800, height: 600 });

    expect(parseExactSize('0x600')).toBeNull();
    expect(parseExactSize('-100x200')).toBeNull();
    expect(parseExactSize('NaNx200')).toBeNull();
    expect(parseExactSize('Infinityx200')).toBeNull();
    expect(parseExactSize('100001x200')).toBeNull();
    expect(parseExactSize('wide')).toBeNull();

    expect(applyExactSize({ x: 700, y: 550, width: 50, height: 40 }, 200, 100, bounds)).toEqual({
      x: 600,
      y: 500,
      width: 200,
      height: 100,
    });
    expect(applyExactSize({ x: 50, y: 50, width: 50, height: 40 }, 2000, 1000, bounds)).toEqual({
      x: 0,
      y: 0,
      width: 800,
      height: 600,
    });
  });

  it('formats pixel hex colours and samples a clamped magnifier grid at screen edges', () => {
    expect(pixelHex(255, 0, 128)).toBe('#FF0080');
    expect(pixelHex(-5, 300, Number.NaN)).toBe('#00FF00');

    // 2×2 RGBA image: top-left red, top-right green, bottom-left blue, bottom-right white.
    const pixels = new Uint8ClampedArray([255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255]);
    const corner = sampleGrid(pixels, 2, 2, 0, 0, 3);
    expect(corner.x).toBe(0);
    expect(corner.y).toBe(0);
    expect(corner.centerHex).toBe('#FF0000');
    expect(corner.cells).toHaveLength(9);
    // Out-of-bounds neighbors clamp to edge pixels.
    expect(corner.cells[0]).toBe('#FF0000');
    expect(corner.cells[8]).toBe('#FFFFFF');

    const full = sampleGrid(pixels, 2, 2, 1, 1);
    expect(full.cells).toHaveLength(MAGNIFIER_GRID * MAGNIFIER_GRID);
    expect(full.centerHex).toBe('#FFFFFF');
  });

  it('remembers its state safely', () => {
    const store = memoryStorage();
    expect(rememberOverlayState({ mode: 'screen', area: { x: 12, y: 24, width: 300, height: 180 } }, store)).toBe(true);
    expect(loadOverlayState(store)).toEqual({ mode: 'screen', area: { x: 12, y: 24, width: 300, height: 180 } });
    // A mode from an earlier version is gone, but its area still helps.
    const older = memoryStorage({ [OVERLAY_STORAGE_KEY]: JSON.stringify({ mode: 'record', delay: 5 }) });
    expect(loadOverlayState(older)).toEqual({ mode: 'area', area: null });

    // Malformed JSON and throwing storage fall back cleanly.
    const broken = memoryStorage({ [OVERLAY_STORAGE_KEY]: '{not-json' });
    expect(loadOverlayState(broken)).toEqual({ mode: 'area', area: null });
    const throwing: StorageLike = {
      getItem: () => {
        throw new Error('blocked');
      },
      setItem: () => {
        throw new Error('blocked');
      },
    };
    expect(rememberOverlayState({ mode: 'area', area: null }, throwing)).toBe(false);
    expect(loadOverlayState(throwing)).toEqual({ mode: 'area', area: null });
  });
});

describe('OverlayWindow', () => {
  let wrapper: VueWrapper | undefined;

  function firePointer(
    el: Element,
    type: string,
    x: number,
    y: number,
    options: { pointerId?: number; shiftKey?: boolean; altKey?: boolean } = {},
  ) {
    const event = new Event(type, { bubbles: true, cancelable: true }) as PointerEvent;
    Object.defineProperties(event, {
      clientX: { value: x },
      clientY: { value: y },
      button: { value: 0 },
      pointerId: { value: options.pointerId ?? 1 },
      shiftKey: { value: options.shiftKey ?? false },
      altKey: { value: options.altKey ?? false },
    });
    el.dispatchEvent(event);
  }

  beforeEach(() => {
    doneMock.mockReset().mockResolvedValue(undefined);
    try {
      window.localStorage.clear();
    } catch {
      // Ignore if storage is unavailable.
    }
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
    expect(wrapper.get('.overlay-size').text()).toContain('300 × 180 px');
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

  it('offers only what it can do', async () => {
    wrapper = mount(OverlayWindow, { attachTo: document.body });
    await flushPromises();
    expect(wrapper.findAll('[data-mode-btn]').map((b) => b.text())).toEqual(['Area', 'Screen', 'Colour']);
  });

  it('takes the whole screen with one click in Screen mode', async () => {
    wrapper = mount(OverlayWindow, { attachTo: document.body, props: { initialMode: 'screen' } });
    await flushPromises();
    firePointer(wrapper.get('.overlay-root').element, 'pointerdown', 100, 80);
    await flushPromises();
    expect(doneMock).toHaveBeenCalledWith({
      token: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
      area: { x: 150, y: 0, w: 1200, h: 900 },
      cancel: false,
    });
  });

  it('takes no picture in Colour mode', async () => {
    wrapper = mount(OverlayWindow, { attachTo: document.body, props: { initialMode: 'colour' } });
    await flushPromises();
    firePointer(wrapper.get('.overlay-root').element, 'pointerdown', 100, 80);
    window.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', code: 'Space', bubbles: true, cancelable: true }));
    await flushPromises();
    expect(doneMock).not.toHaveBeenCalled();
    expect(wrapper.text()).toContain('Click a colour');
  });

  it('constrains drags with Shift, shows snap guides unless Alt is held, and displays magnifier coordinates', async () => {
    wrapper = mount(OverlayWindow, { attachTo: document.body });
    await flushPromises();

    const root = wrapper.get('.overlay-root').element;
    firePointer(root, 'pointerdown', 100, 100);
    firePointer(root, 'pointermove', 220, 160, { shiftKey: true });
    await flushPromises();

    // Square of 120×120 CSS px at 1.5x => 180×180 real px.
    expect(wrapper.get('.overlay-size').text()).toContain('180 × 180 px');
    // Magnifier shows real pixel coordinates: originX 150 + 220 * 1.5 = 480, 160 * 1.5 = 240.
    expect(wrapper.get('.overlay-magnifier').text()).toContain('480, 240');

    firePointer(root, 'pointerup', 220, 160);
    await flushPromises();

    // The left edge comes within 5 px of the edge of the screen.
    const selection = wrapper.get('.overlay-selection').element;
    firePointer(selection, 'pointerdown', 120, 120);
    firePointer(root, 'pointermove', 25, 120);
    await flushPromises();
    expect(wrapper.find('.overlay-guide.v').exists()).toBe(true);

    // Holding Alt bypasses snapping and hides the guide line.
    firePointer(root, 'pointermove', 25, 120, { altKey: true });
    await flushPromises();
    expect(wrapper.find('.overlay-guide.v').exists()).toBe(false);
  });

  it('supports a full keyboard-only workflow with mode switch, exact size, arrows, Space, Enter and Escape', async () => {
    const store = memoryStorage();
    wrapper = mount(OverlayWindow, {
      attachTo: document.body,
      props: {
        storage: store,
        initialLastArea: { x: 40, y: 20, width: 100, height: 80 },
      },
    });
    await flushPromises();

    await wrapper.get('[data-mode-btn="screen"]').trigger('click');
    expect(loadOverlayState(store).mode).toBe('screen');
    await wrapper.get('[data-mode-btn="area"]').trigger('click');

    // Exact size input applies real pixel dimensions on Enter without confirming.
    const input = wrapper.get('.overlay-size-input');
    await input.setValue('bad');
    await input.trigger('keydown', { key: 'Enter' });
    expect(wrapper.get('.overlay-size-error').text()).toBe('Use W × H');

    await input.setValue('300 × 180');
    await input.trigger('keydown', { key: 'Enter' });
    expect(wrapper.find('.overlay-size-error').exists()).toBe(false);
    expect(wrapper.get('.overlay-size').text()).toContain('300 × 180 px');
    expect(doneMock).not.toHaveBeenCalled();

    // Nudge with Arrow (1 px) and Shift+Arrow (10 px) in CSS px.
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true, cancelable: true }));
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', shiftKey: true, bubbles: true, cancelable: true }));
    await flushPromises();

    // Confirm with Enter: (1, 10) CSS => originX 150 + 1.5 = 152, 15.
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
    await flushPromises();

    expect(doneMock).toHaveBeenCalledTimes(1);
    expect(doneMock).toHaveBeenCalledWith({
      token: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
      area: { x: 152, y: 15, w: 300, h: 180 },
      cancel: false,
    });

    // Fresh overlay: Space captures the entire screen immediately.
    doneMock.mockReset();
    wrapper.unmount();
    wrapper = mount(OverlayWindow, { attachTo: document.body, props: { storage: store } });
    await flushPromises();

    window.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', code: 'Space', bubbles: true, cancelable: true }));
    await flushPromises();

    expect(doneMock).toHaveBeenCalledWith({
      token: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
      area: { x: 150, y: 0, w: 1200, h: 900 },
      cancel: false,
    });

    // Same area again is disabled when there is no prior area.
    wrapper.unmount();
    wrapper = mount(OverlayWindow, { attachTo: document.body, props: { initialLastArea: null } });
    await flushPromises();
    expect(wrapper.get('button:disabled').text()).toBe('Same area again');
  });
});
