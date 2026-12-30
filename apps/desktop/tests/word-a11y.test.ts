import { caret, choose } from './word-hand';
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { nextTick } from 'vue';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { lookCss } from '@/words/layout';
import { wordEditor } from '@/words/editor';
import ReviewMargin from '@/words/ReviewMargin.vue';
import WordPages from '@/words/WordPages.vue';
import WordReview from '@/words/WordReview.vue';
import type { Block, Review } from '@/words/review';

const send = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: send }));

enableAutoUnmount(afterEach);

const file = { handle: 'handle', name: 'Letter.docx' } as OpenedFile;

beforeEach(() => {
  localStorage.clear();
  send.mockReset();
});

it('computes #ffffff vs #12171c foreground from background luminance for highlight and shading when no explicit color is set', () => {
  // Light highlight -> dark ink
  expect(lookCss({ highlight: 'yellow' })).toMatchObject({ backgroundColor: '#FFFF00', color: '#12171c' });
  // Dark highlight -> white ink
  expect(lookCss({ highlight: 'darkBlue' })).toMatchObject({ backgroundColor: '#000080', color: '#ffffff' });
  expect(lookCss({ highlight: 'blue' })).toMatchObject({ backgroundColor: '#0000FF', color: '#ffffff' });
  // Light shading -> dark ink
  expect(lookCss({ shading: '#F3F6FA' })).toMatchObject({ backgroundColor: '#F3F6FA', color: '#12171c' });
  // Dark shading -> white ink
  expect(lookCss({ shading: '#1A2433' })).toMatchObject({ backgroundColor: '#1A2433', color: '#ffffff' });
  // Explicit run color is preserved
  expect(lookCss({ shading: '#1A2433', color: '#FFD166' })).toMatchObject({
    backgroundColor: '#1A2433',
    color: '#FFD166',
  });
});

it('restores focus and announces via editor.message after Accept, Refuse, and Remove comment in ReviewMargin', async () => {
  const editor = wordEditor({
    review: () => {},
    page: () => undefined,
    suggested: () => {},
  });
  const blocks: Block[] = [
    { text: 'First revised', before: 'First original', author: 'Maya', locked: false },
    { text: 'Second revised', before: 'Second original', author: 'Leo', locked: false },
    { text: 'Commented paragraph', comment: 'Please double-check', author: 'Aria', locked: false },
  ];
  const review: Review = {
    revision: 'r1',
    comments: true,
    blocks,
    notes: [],
  };
  editor.loaded.value = review;
  editor.blocks.value = blocks;

  const wrapper = mount(ReviewMargin, { props: { editor }, attachTo: document.body });

  // Accept first suggestion -> announces and moves focus to next card title
  await wrapper.findAll('button.decision.yes')[0]!.trigger('click');
  await nextTick();
  expect(editor.message.value).toBe('Suggestion accepted.');
  expect((document.activeElement as HTMLElement)?.className).toContain('card-title');
  expect((document.activeElement as HTMLElement)?.textContent).toContain('Leo');

  // Refuse remaining suggestion -> announces and moves focus to remaining comment card title
  await wrapper.find('button.decision.no').trigger('click');
  await nextTick();
  expect(editor.message.value).toBe('Suggestion refused.');
  expect((document.activeElement as HTMLElement)?.textContent).toContain('Aria');

  // Remove last comment -> announces and moves focus to comment input when cards are empty
  await wrapper.find('button.decision').trigger('click');
  await nextTick();
  expect(editor.message.value).toBe('Comment removed.');
  expect((document.activeElement as HTMLElement)?.id).toBe('word-comment');
});

it('opens Review at its heading, keeps focus after posting and returns to the toggle on Escape', async () => {
  send.mockResolvedValue({ revision: 'r', comments: true, blocks: [{ text: 'Hello', locked: false }] });
  const ui = mount(WordReview, { props: { id: 'review-keys', file }, attachTo: document.body });
  await flushPromises();
  const toggle = ui.get('[aria-label="Review (0)"]');
  await toggle.trigger('click');
  await flushPromises();
  expect(document.activeElement).toBe(ui.get('.review h2').element);
  const input = ui.get('.review textarea');
  await input.setValue('Check this');
  await ui.get('.review .btn').trigger('click');
  await nextTick();
  const title = ui.get('.review .card-title');
  expect(document.activeElement).toBe(title.element);
  await title.trigger('keydown', { key: 'Escape' });
  await nextTick();
  expect(ui.find('.review').exists()).toBe(false);
  expect(document.activeElement).toBe(toggle.element);
  expect(ui.get('[aria-label="Insert link"]').attributes('title')).toContain('paragraph');
});

it('keeps the keyboard on the ruler through successive changes to the selected paragraph', async () => {
  send.mockResolvedValue({ revision: 'r', comments: true, blocks: [{ text: 'Hello', locked: false }] });
  const ui = mount(WordReview, { props: { id: 'ruler-keys', file }, attachTo: document.body });
  await flushPromises();
  const slider = ui.get<HTMLButtonElement>('[aria-label="Left indent"]');
  slider.element.focus();
  for (let i = 0; i < 2; i++) {
    const was = Number(slider.attributes('aria-valuenow'));
    await slider.trigger('keydown', { key: 'ArrowRight' });
    await nextTick();
    expect(Number(slider.attributes('aria-valuenow'))).toBeGreaterThan(was);
    expect(document.activeElement).toBe(slider.element);
  }
});

it('closes WordPages on Escape and restores focus to PDF preview toggle in WordReview', async () => {
  const review: Review = {
    revision: 'r1',
    comments: true,
    blocks: [{ text: 'Hello world', locked: false }],
    notes: [],
  };
  send.mockImplementation(async (_name, payload) => {
    if (payload.kind === 'words.pages') {
      return { page: 1, count: 1, image: '', warnings: [] };
    }
    return review;
  });

  // Direct WordPages Esc check
  const pagesOnly = mount(WordPages, {
    props: { revision: 'r1', comments: true, blocks: review.blocks },
    attachTo: document.body,
  });
  await flushPromises();
  await pagesOnly.get('aside[aria-label="PDF layout"]').trigger('keydown', { key: 'Escape' });
  expect(pagesOnly.emitted('close')).toHaveLength(1);

  // Full WordReview toggle -> Esc -> focus restored to PDF preview button
  const wrapper = mount(WordReview, {
    props: { id: 'words-pages-test', file },
    attachTo: document.body,
    global: { stubs: { teleport: true } },
  });
  await flushPromises();

  const toggle = wrapper.get('button[aria-label="PDF preview"]');
  await toggle.trigger('click');
  await flushPromises();
  const panel = wrapper.get('aside[aria-label="PDF layout"]');
  await panel.trigger('keydown', { key: 'Escape' });
  await nextTick();
  expect(wrapper.find('aside[aria-label="PDF layout"]').exists()).toBe(false);
  expect(document.activeElement).toBe(toggle.element);
});

it('wires role="alert", aria-describedby, and aria-invalid on the WordReview Link annotation input', async () => {
  send.mockImplementation(async () => ({
    revision: 'r1',
    comments: true,
    blocks: [{ text: 'Visit example', locked: false }],
    notes: [],
  }));
  const wrapper = mount(WordReview, {
    props: { id: 'words-link-test', file },
    attachTo: document.body,
    global: { stubs: { teleport: true } },
  });
  await flushPromises();

  // Select text in paragraph 1 so Link annotation can open
  await choose(wrapper.get('[aria-label="Paragraph 1"]'), 0, 5);

  const bar = wrapper.findComponent({ name: 'SelectionBar' });
  bar.vm.$emit('link');
  await nextTick();

  const input = wrapper.get('form.annotation input.input');
  expect(input.attributes('aria-invalid')).toBe('false');
  expect(input.attributes('aria-describedby')).toBe('word-annotation-hint');

  // Enter an invalid link scheme
  await input.setValue('javascript:alert(1)');
  await nextTick();

  const alert = wrapper.get('#word-annotation-error[role="alert"]');
  expect(alert.text()).toContain('Use https://, http:// or mailto:');
  expect(input.attributes('aria-invalid')).toBe('true');
  expect(input.attributes('aria-describedby')).toBe('word-annotation-error');
});

it('adds and edits each note at the selected endpoint without moving the caret or changing the words', async () => {
  send.mockImplementation(async (_, args) =>
    args?.kind === 'words.read' ? { revision: 'r', comments: true, blocks: [{ text: 'One two three', locked: false }] } : null,
  );
  const ui = mount(WordReview, {
    props: { id: 'word-notes', file },
    attachTo: document.body,
    global: { stubs: { teleport: true } },
  });
  await flushPromises();
  const line = ui.get('[aria-label="Paragraph 1"]');
  async function open(kind: 'Footnote' | 'Endnote', from: number, to = from) {
    await choose(line, from, to);
    await ui.get('[data-title=Insert]').trigger('click');
    await ui.get(`[aria-label="${kind}"]`).trigger('click');
    await flushPromises();
  }
  async function apply(text: string, prior = '') {
    const input = ui.get<HTMLInputElement>('form.annotation input');
    expect(input.element.value).toBe(prior);
    await input.setValue(text);
    await ui.get('form.annotation').trigger('submit');
    await flushPromises();
    expect(document.activeElement).toBe(line.element);
    expect(line.text()).toBe('One two three');
  }
  await open('Endnote', 7);
  expect(ui.get('#word-annotation-hint').text()).toContain('end of the document');
  await apply('At the end');
  expect(caret(line)).toBe(7);
  await open('Footnote', 0, 3);
  expect(ui.get('#word-annotation-hint').text()).toContain('foot of the page');
  await apply('On this page');
  expect(line.findAll('[data-note]').map((r) => [r.text(), r.attributes('title')])).toEqual([
    ['One', 'Footnote: On this page'],
    ['two', 'Endnote: At the end'],
  ]);
  await open('Footnote', 7);
  expect(ui.find('form.annotation').exists()).toBe(false);
  await open('Endnote', 0, 7);
  await apply('Revised', 'At the end');
  await open('Endnote', 7);
  await apply('', 'Revised');
  expect(line.findAll('[data-note]')).toHaveLength(1);
  await ui.get('[aria-label=Undo]').trigger('click');
  expect(line.get('[data-note="2"]').attributes('title')).toBe('Endnote: Revised');
});
