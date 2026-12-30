import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  AUTO_CLOSE_MS,
  CARD_GAP,
  CARD_HEIGHT,
  CARD_WIDTH,
  MARGIN,
  MAX_CARDS,
  actionsFor,
  cardFromSearch,
  cardPosition,
  createTimer,
  formatCardDuration,
  isExpired,
  needsDiscardConfirm,
  pauseTimer,
  previewHandleFor,
  remainingMs,
  resumeTimer,
  stackCards,
  type CardItem,
} from '@/capture/card/card';
import CardWindow from '@/capture/card/CardWindow.vue';

const bridge = vi.hoisted(() => ({ act: vi.fn() }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  nativeCardAct: bridge.act,
}));

const TAKE_1 = '00000000000000000000000000000001';
const TAKE_2 = '00000000000000000000000000000002';
const TAKE_3 = '00000000000000000000000000000003';
const TAKE_4 = '00000000000000000000000000000004';

const pictureItem: CardItem = {
  take: TAKE_1,
  kind: 'picture',
  title: 'Screen shot',
  width: 800,
  height: 600,
  availableActions: ['copy', 'save', 'mark', 'pin', 'text', 'discard'],
};

const shortVideoItem: CardItem = {
  take: TAKE_2,
  kind: 'video',
  title: 'Short clip',
  durationMs: 60_000,
  width: 1280,
  height: 720,
  availableActions: ['play', 'save', 'studio', 'gif', 'discard'],
};

const longVideoItem: CardItem = {
  take: TAKE_3,
  kind: 'video',
  title: 'Long clip',
  durationMs: 60_001,
  width: 1280,
  height: 720,
  availableActions: ['play', 'save', 'studio', 'gif', 'discard'],
};

let wrapper: VueWrapper | undefined;

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date('2026-01-01T00:00:00.000Z'));
  bridge.act.mockReset().mockResolvedValue(undefined);
});

afterEach(() => {
  wrapper?.unmount();
  wrapper = undefined;
  document.body.innerHTML = '';
  vi.useRealTimers();
});

describe('card helpers', () => {
  it('orders picture and video actions and hides unavailable ones', () => {
    expect(actionsFor('picture', ['discard', 'text', 'copy', 'play']).map((a) => a.label)).toEqual(['Copy', 'Text', 'Discard']);
    expect(actionsFor('video', ['gif', 'save', 'play', 'copy']).map((a) => a.label)).toEqual(['Play', 'Save', 'GIF']);
    expect(actionsFor('picture', ['copy', 'save', 'mark', 'pin', 'text', 'discard']).map((a) => a.label)).toEqual([
      'Copy',
      'Save',
      'Mark',
      'Pin',
      'Text',
      'Discard',
    ]);
    expect(actionsFor('video', ['play', 'save', 'studio', 'gif', 'discard']).map((a) => a.label)).toEqual([
      'Play',
      'Save',
      'Studio',
      'GIF',
      'Discard',
    ]);
  });

  it('asks confirmation only for recordings strictly longer than one minute', () => {
    expect(needsDiscardConfirm({ kind: 'picture' })).toBe(false);
    expect(needsDiscardConfirm({ kind: 'picture', durationMs: 120_000 })).toBe(false);
    expect(needsDiscardConfirm({ kind: 'video', durationMs: 59_999 })).toBe(false);
    expect(needsDiscardConfirm({ kind: 'video', durationMs: 60_000 })).toBe(false);
    expect(needsDiscardConfirm({ kind: 'video', durationMs: 60_001 })).toBe(true);
    expect(needsDiscardConfirm({ kind: 'video', durationMs: 185_000 })).toBe(true);
  });

  it('pauses the six second timer on hover or focus and resumes when both leave', () => {
    let timer = createTimer(1000, AUTO_CLOSE_MS);
    expect(remainingMs(timer, 3000)).toBe(4000);
    expect(isExpired(timer, 6999)).toBe(false);
    expect(isExpired(timer, 7000)).toBe(true);

    timer = pauseTimer(timer, 3000, 'hover');
    expect(remainingMs(timer, 20_000)).toBe(4000);
    expect(isExpired(timer, 20_000)).toBe(false);

    timer = pauseTimer(timer, 20_000, 'focus');
    timer = resumeTimer(timer, 21_000, 'hover');
    expect(remainingMs(timer, 30_000)).toBe(4000);
    expect(isExpired(timer, 30_000)).toBe(false);

    timer = resumeTimer(timer, 30_000, 'focus');
    expect(isExpired(timer, 33_999)).toBe(false);
    expect(isExpired(timer, 34_000)).toBe(true);
  });

  it('keeps at most three cards and drops the oldest first', () => {
    let cards: { take: string }[] = [];
    cards = stackCards(cards, { take: TAKE_1 }, MAX_CARDS);
    cards = stackCards(cards, { take: TAKE_2 }, MAX_CARDS);
    cards = stackCards(cards, { take: TAKE_3 }, MAX_CARDS);
    cards = stackCards(cards, { take: TAKE_4 }, MAX_CARDS);
    expect(cards.map((c) => c.take)).toEqual([TAKE_2, TAKE_3, TAKE_4]);

    cards = stackCards(cards, { take: TAKE_2 }, MAX_CARDS);
    expect(cards.map((c) => c.take)).toEqual([TAKE_3, TAKE_4, TAKE_2]);
  });

  it('places cards cleanly in all four corners including offset secondary monitors', () => {
    const standard = { x: 0, y: 0, width: 1920, height: 1080 };
    expect(cardPosition('top-left', standard, 0)).toEqual({ x: MARGIN, y: MARGIN });
    expect(cardPosition('top-right', standard, 0)).toEqual({ x: 1920 - MARGIN - CARD_WIDTH, y: MARGIN });
    expect(cardPosition('bottom-left', standard, 0)).toEqual({ x: MARGIN, y: 1080 - MARGIN - CARD_HEIGHT });
    expect(cardPosition('bottom-right', standard, 0)).toEqual({
      x: 1920 - MARGIN - CARD_WIDTH,
      y: 1080 - MARGIN - CARD_HEIGHT,
    });
    expect(cardPosition('bottom-right', standard, 1).y).toBe(1080 - MARGIN - CARD_HEIGHT - (CARD_HEIGHT + CARD_GAP));
    expect(cardPosition('top-left', standard, 1).y).toBe(MARGIN + CARD_HEIGHT + CARD_GAP);

    const secondary = { x: -1440, y: -120, width: 1440, height: 900 };
    expect(cardPosition('top-left', secondary, 0)).toEqual({ x: -1440 + MARGIN, y: -120 + MARGIN });
    expect(cardPosition('bottom-right', secondary, 0)).toEqual({
      x: -MARGIN - CARD_WIDTH,
      y: 780 - MARGIN - CARD_HEIGHT,
    });
  });

  it('refuses file paths when choosing preview handles and reads safe query strings', () => {
    expect(previewHandleFor({ take: TAKE_1, token: '/Users/me/secret.png' })).toBe(`take/${TAKE_1}/preview`);
    expect(previewHandleFor({ take: '../bad', token: 'C:\\secret.png' })).toBeNull();
    expect(formatCardDuration(65_000)).toBe('01:05');

    const parsed = cardFromSearch(
      `?window=capture-card&take=${TAKE_2}&kind=video&title=Demo%20clip&durationMs=65000&actions=play,save`,
    );
    expect(parsed).toEqual({
      take: TAKE_2,
      kind: 'video',
      title: 'Demo clip',
      durationMs: 65_000,
      availableActions: ['play', 'save'],
      slot: 0,
    });
  });
});

describe('CardWindow.vue', () => {
  it('hides unavailable actions and discards pictures directly', async () => {
    wrapper = mount(CardWindow, {
      attachTo: document.body,
      props: {
        item: { ...pictureItem, availableActions: ['copy', 'discard'] },
      },
    });
    await flushPromises();

    const labels = wrapper.findAll('.actions button').map((b) => b.attributes('aria-label'));
    expect(labels).toEqual(['Copy', 'Discard']);
    expect(wrapper.text()).not.toContain('Mark');
    expect(wrapper.text()).not.toContain('Pin');

    await wrapper.get('button[aria-label="Discard"]').trigger('click');
    await flushPromises();
    expect(wrapper.find('[role="group"][aria-label="Confirm discard"]').exists()).toBe(false);
    expect(bridge.act).toHaveBeenLastCalledWith({ action: 'discard', take: TAKE_1 });
  });

  it('shows an inline discard prompt only for recordings longer than one minute', async () => {
    wrapper = mount(CardWindow, {
      attachTo: document.body,
      props: { item: shortVideoItem },
    });
    await flushPromises();

    await wrapper.get('button[aria-label="Discard"]').trigger('click');
    await flushPromises();
    expect(wrapper.find('[role="group"][aria-label="Confirm discard"]').exists()).toBe(false);
    expect(bridge.act).toHaveBeenLastCalledWith({ action: 'discard', take: TAKE_2 });

    wrapper.unmount();
    bridge.act.mockReset().mockResolvedValue(undefined);

    wrapper = mount(CardWindow, {
      attachTo: document.body,
      props: { item: longVideoItem },
    });
    await flushPromises();

    await wrapper.get('button[aria-label="Discard"]').trigger('click');
    await flushPromises();
    expect(bridge.act).not.toHaveBeenCalledWith(expect.objectContaining({ action: 'discard' }));

    const prompt = wrapper.get('[role="group"][aria-label="Confirm discard"]');
    expect(prompt.text()).toContain('Discard this recording?');
    await prompt.get('button.danger').trigger('click');
    await flushPromises();
    expect(bridge.act).toHaveBeenLastCalledWith({ action: 'discard', take: TAKE_3, name: 'confirmed' });
  });

  it('pauses auto-close while hovered or focused and closes on Escape', async () => {
    wrapper = mount(CardWindow, {
      attachTo: document.body,
      props: { item: pictureItem },
    });
    await flushPromises();

    const card = wrapper.get('section.card');
    await card.trigger('pointerenter');
    vi.advanceTimersByTime(15_000);
    await flushPromises();
    expect(bridge.act).toHaveBeenCalledWith({ action: 'hover', take: TAKE_1 });
    expect(bridge.act).not.toHaveBeenCalledWith(expect.objectContaining({ action: 'close' }));

    await card.trigger('focusin');
    await card.trigger('pointerleave');
    vi.advanceTimersByTime(15_000);
    await flushPromises();
    expect(bridge.act).not.toHaveBeenCalledWith(expect.objectContaining({ action: 'close' }));

    await card.trigger('keydown', { key: 'Escape' });
    await flushPromises();
    expect(bridge.act).toHaveBeenLastCalledWith({ action: 'close', take: TAKE_1 });
  });

  it('auto-closes after six seconds when left idle', async () => {
    wrapper = mount(CardWindow, {
      attachTo: document.body,
      props: { item: pictureItem },
    });
    await flushPromises();

    vi.advanceTimersByTime(5_800);
    await flushPromises();
    expect(bridge.act).not.toHaveBeenCalledWith(expect.objectContaining({ action: 'close' }));

    vi.advanceTimersByTime(400);
    await flushPromises();
    expect(bridge.act).toHaveBeenLastCalledWith({ action: 'close', take: TAKE_1 });
  });
});
