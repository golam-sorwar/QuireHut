import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  allowClicksMenuState,
  anyClickThrough,
  arrowMove,
  canAddPin,
  clampOpacity,
  MAX_OPACITY,
  MAX_PINS,
  MAX_SIDE,
  MIN_OPACITY,
  MIN_SIDE,
  resizeKeepingAspect,
} from '@/capture/pins/pins';
import PinWindow from '@/capture/pins/PinWindow.vue';

const bridge = vi.hoisted(() => ({ act: vi.fn() }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  nativePinAct: bridge.act,
}));

const TOKEN = '0123456789abcdef0123456789abcdef';
let wrapper: VueWrapper | undefined;

beforeEach(() => {
  bridge.act.mockReset().mockResolvedValue(undefined);
});

afterEach(() => {
  wrapper?.unmount();
  wrapper = undefined;
  document.body.innerHTML = '';
});

function mountPin(props: Record<string, unknown> = {}) {
  wrapper = mount(PinWindow, {
    attachTo: document.body,
    props: {
      token: TOKEN,
      take: 'shot-42',
      width: 400,
      height: 200,
      aspect: 2,
      opacity: 1,
      clickThrough: false,
      label: 'Design mock',
      ...props,
    },
  });
  return wrapper;
}

describe('pin helpers', () => {
  it('allows up to twenty pins and refuses the twenty-first', () => {
    expect(MAX_PINS).toBe(20);
    expect(canAddPin(0)).toBe(true);
    expect(canAddPin(19)).toBe(true);
    expect(canAddPin(20)).toBe(false);
    expect(canAddPin(25)).toBe(false);
    expect(canAddPin(-1)).toBe(false);
  });

  it('keeps the picture aspect ratio and bounds while resizing', () => {
    expect(resizeKeepingAspect(800, 400, 2, 1200)).toEqual({ width: 1200, height: 600 });
    expect(resizeKeepingAspect(800, 400, 2, 200)).toEqual({ width: 200, height: 100 });
    expect(resizeKeepingAspect(800, 400, 2, 10)).toEqual({ width: MIN_SIDE * 2, height: MIN_SIDE });
    expect(resizeKeepingAspect(800, 400, 2, 20_000)).toEqual({ width: MAX_SIDE, height: MAX_SIDE / 2 });
    expect(resizeKeepingAspect(400, 800, 0.5, 6000)).toEqual({ width: MAX_SIDE / 2, height: MAX_SIDE });
  });

  it('clamps opacity between 0.2 and 1 and handles non-finite values', () => {
    expect(clampOpacity(0.05)).toBe(MIN_OPACITY);
    expect(clampOpacity(0.65)).toBe(0.65);
    expect(clampOpacity(1.4)).toBe(MAX_OPACITY);
    expect(clampOpacity(Number.NaN)).toBe(MAX_OPACITY);
    expect(clampOpacity(Number.POSITIVE_INFINITY)).toBe(MAX_OPACITY);
  });

  it('moves by one pixel with arrow keys and ten pixels with shift', () => {
    expect(arrowMove('ArrowLeft', false)).toEqual({ dx: -1, dy: 0 });
    expect(arrowMove('ArrowRight', false)).toEqual({ dx: 1, dy: 0 });
    expect(arrowMove('ArrowUp', false)).toEqual({ dx: 0, dy: -1 });
    expect(arrowMove('ArrowDown', false)).toEqual({ dx: 0, dy: 1 });
    expect(arrowMove('ArrowLeft', true)).toEqual({ dx: -10, dy: 0 });
    expect(arrowMove('ArrowDown', true)).toEqual({ dx: 0, dy: 10 });
    expect(arrowMove('Enter', false)).toBeNull();
  });

  it('tracks click-through state and enables the menu recovery item', () => {
    expect(anyClickThrough([])).toBe(false);
    expect(allowClicksMenuState([{ clickThrough: false }])).toEqual({
      enabled: false,
      label: 'Pinned pictures: allow clicks',
    });
    const list = [{ clickThrough: false }, { clickThrough: true }];
    expect(anyClickThrough(list)).toBe(true);
    expect(allowClicksMenuState(list)).toEqual({
      enabled: true,
      label: 'Pinned pictures: allow clicks',
    });
  });
});

describe('PinWindow', () => {
  it('renders the pinned picture preview URL with accessible controls', () => {
    const ui = mountPin();
    const img = ui.get('img.pin-image');
    expect(img.attributes('src')).toBe('/ffmedia/take/shot-42/preview');
    expect(img.attributes('alt')).toBe('Design mock');
    expect(ui.get('input[type="range"]').attributes('aria-label')).toBe('Opacity');
    expect(ui.find('button[aria-label="Click through"]').exists()).toBe(true);
    expect(ui.find('button[aria-label="Copy picture"]').exists()).toBe(true);
    expect(ui.find('button[aria-label="Close pinned picture"]').exists()).toBe(true);
    expect(ui.find('button[aria-label="Resize pinned picture"]').exists()).toBe(true);
  });

  it('adjusts opacity through the slider and plus or minus keys', async () => {
    const ui = mountPin();
    const slider = ui.get('input[type="range"]');
    await slider.setValue('0.45');
    await flushPromises();
    expect(bridge.act).toHaveBeenLastCalledWith({ action: 'opacity', token: TOKEN, opacity: 0.45 });
    expect(ui.get('img.pin-image').attributes('style')).toContain('opacity: 0.45');

    await ui.get('main.pin-window').trigger('keydown', { key: '-' });
    await flushPromises();
    expect(bridge.act).toHaveBeenLastCalledWith({ action: 'opacity', token: TOKEN, opacity: 0.4 });

    await ui.get('main.pin-window').trigger('keydown', { key: '+' });
    await flushPromises();
    expect(bridge.act).toHaveBeenLastCalledWith({ action: 'opacity', token: TOKEN, opacity: 0.45 });
  });

  it('moves the pinned picture with arrow keys and shift arrow keys', async () => {
    const ui = mountPin();
    const root = ui.get('main.pin-window');
    await root.trigger('keydown', { key: 'ArrowRight' });
    await flushPromises();
    expect(bridge.act).toHaveBeenLastCalledWith({ action: 'move', token: TOKEN, dx: 1, dy: 0 });

    await root.trigger('keydown', { key: 'ArrowUp', shiftKey: true });
    await flushPromises();
    expect(bridge.act).toHaveBeenLastCalledWith({ action: 'move', token: TOKEN, dx: 0, dy: -10 });
  });

  it('toggles click-through mode and shows the menu recovery notice', async () => {
    const ui = mountPin();
    expect(ui.find('.pin-notice').exists()).toBe(false);

    const toggle = ui.get('button[aria-label="Click through"]');
    await toggle.trigger('click');
    await flushPromises();
    expect(bridge.act).toHaveBeenLastCalledWith({ action: 'click-through', token: TOKEN, clickThrough: true });
    expect(toggle.attributes('aria-pressed')).toBe('true');
    expect(ui.get('.pin-notice').text()).toContain('restore clicks from the menu or tray');

    await toggle.trigger('click');
    await flushPromises();
    expect(bridge.act).toHaveBeenLastCalledWith({ action: 'click-through', token: TOKEN, clickThrough: false });
    expect(ui.find('.pin-notice').exists()).toBe(false);
  });

  it('copies the picture and closes only on explicit close or Ctrl+W', async () => {
    const ui = mountPin();
    await ui.get('main.pin-window').trigger('keydown', { key: 'Escape' });
    await flushPromises();
    expect(bridge.act).not.toHaveBeenCalled();

    await ui.get('button[aria-label="Copy picture"]').trigger('click');
    await flushPromises();
    expect(bridge.act).toHaveBeenLastCalledWith({ action: 'copy', token: TOKEN });

    await ui.get('main.pin-window').trigger('keydown', { key: 'w', ctrlKey: true });
    await flushPromises();
    expect(bridge.act).toHaveBeenLastCalledWith({ action: 'close', token: TOKEN });

    await ui.get('button[aria-label="Close pinned picture"]').trigger('click');
    await flushPromises();
    expect(bridge.act).toHaveBeenLastCalledWith({ action: 'close', token: TOKEN });
  });

  it('resizes the picture while keeping aspect ratio from the corner handle', async () => {
    const ui = mountPin({ width: 400, height: 200, aspect: 2 });
    const handle = ui.get('button[aria-label="Resize pinned picture"]');
    await handle.trigger('keydown', { key: 'ArrowRight', shiftKey: true });
    await flushPromises();
    expect(bridge.act).toHaveBeenLastCalledWith({ action: 'resize', token: TOKEN, width: 440 });
    expect(bridge.act).toHaveBeenCalledTimes(1);
  });
});
