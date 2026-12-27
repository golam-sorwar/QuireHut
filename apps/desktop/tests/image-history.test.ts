import { flushPromises, shallowMount } from '@vue/test-utils';
import { ref } from 'vue';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { OutputFile } from '@/bindings/OutputFile';
import type { Session } from '@/bindings/Session';
import {
  MAX_HISTORY,
  commitHistory,
  createHistory,
  describeChange,
  jumpHistory,
  listHistory,
  redoHistory,
  resetHistory,
  undoHistory,
} from '@/lib/imageHistory';
import { imageEdits } from '@/lib/store';
import * as studio from '@/lib/studio';
import type { Studio } from '@/lib/studio';
import ImageStudio from '@/views/ImageStudio.vue';

const mocks = vi.hoisted(() => ({ call: vi.fn(), candidate: vi.fn() }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: mocks.call,
  draw: vi.fn(async () => ({ width: 1, height: 1, data: new Uint8ClampedArray(4) })),
}));
vi.mock('@/lib/candidate', () => ({ useCandidate: mocks.candidate }));

const info: Session['info'] = {
  type: 'image',
  width: 800,
  height: 600,
  format: 'jpeg',
  alpha: false,
  pageSizes: [],
  metadata: [],
  channels: 3,
  bitDepth: 8,
  extensionMismatch: false,
  hasGps: false,
  orientation: 1,
  ppi: null,
  frames: 1,
  profile: null,
};
const file: OpenedFile = { handle: 'source', name: 'photo.jpg', revision: 'r1', bytes: 24000, info, error: null };
const makeSession = (): Session => ({
  session: 'img-session',
  info,
  version: 1,
  dirty: false,
  name: file.name,
  bytes: file.bytes,
  undo: null,
  redo: null,
  samePages: true,
  warnings: [],
});
const makeDraft = () => ({
  output: ref<OutputFile | null>({
    handle: 'draft',
    name: file.name,
    saved: false,
    facts: { bytes: 18000, warnings: [], pages: null, quality: 90, width: 800, height: 600, unchanged: false },
  }),
  working: ref(false),
  error: ref(null),
  saving: ref(false),
  touch: vi.fn(),
  stop: vi.fn(),
  ready: ref(true),
  save: vi.fn(async (): Promise<OutputFile | null> => null),
});

const clone = (s: Studio): Studio => JSON.parse(JSON.stringify(s)) as Studio;

describe('imageHistory pure logic', () => {
  it('names every studio edit type cleanly', () => {
    const base = studio.fresh('jpeg', false);

    const mutate = (fn: (s: Studio) => void) => {
      const next = clone(base);
      fn(next);
      return describeChange(base, next);
    };

    expect(mutate((s) => (s.turn = 90))).toBe('Rotate');
    expect(mutate((s) => (s.flipH = true))).toBe('Flip');
    expect(mutate((s) => (s.flipV = true))).toBe('Flip');
    expect(
      mutate((s) => {
        s.straighten = 3.5;
        s.crop = { x: 10, y: 10, w: 700, h: 500 };
      }),
    ).toBe('Straighten');
    expect(
      mutate((s) => {
        s.sheet = [
          { x: 0.1, y: 0.1 },
          { x: 0.9, y: 0.1 },
          { x: 0.9, y: 0.9 },
          { x: 0.1, y: 0.9 },
        ];
      }),
    ).toBe('Scan clean-up');
    expect(mutate((s) => (s.look = 'black-white'))).toBe('Scan clean-up');
    expect(mutate((s) => (s.cutout = studio.separate()))).toBe('Cut out');
    expect(mutate((s) => (s.crop = { x: 20, y: 30, w: 400, h: 300 }))).toBe('Crop');
    expect(mutate((s) => (s.adjust.exposure = 0.75))).toBe('Adjustments');
    expect(mutate((s) => s.hide.areas.push({ x: 10, y: 10, w: 50, h: 50 }))).toBe('Annotate');
    expect(
      mutate((s) =>
        s.shapes.push({
          kind: 'arrow',
          points: [
            { x: 0.1, y: 0.1 },
            { x: 0.5, y: 0.5 },
          ],
          colour: '#d92d20',
          width: 0.01,
          fill: null,
          opacity: 1,
        }),
      ),
    ).toBe('Annotate');
    expect(
      mutate((s) =>
        s.labels.push({
          text: 'Draft',
          x: 0.5,
          y: 0.5,
          size: 0.08,
          colour: '#ffffff',
          opacity: 1,
          angle: 0,
          tile: false,
          bold: true,
        }),
      ),
    ).toBe('Annotate');
    expect(
      mutate((s) => {
        s.logo = { file, x: 0.8, y: 0.8, width: 0.2, opacity: 1, angle: 0, tile: false };
      }),
    ).toBe('Annotate');
    expect(
      mutate((s) => {
        s.size = { w: 600, h: 600 };
        s.locked = false;
        s.mode = 'cover';
        s.format = 'jpeg';
        s.limit = 199_999;
      }),
    ).toBe('Resize');
    expect(mutate((s) => (s.format = 'png'))).toBe('Format');
    expect(mutate((s) => (s.lossless = true))).toBe('Format');
    expect(mutate((s) => (s.limit = 150_000))).toBe('Size limit');
    expect(mutate((s) => (s.quality = 75))).toBe('Quality');
    expect(mutate((s) => (s.policy = 'strip'))).toBe('Photo details');
    expect(mutate((s) => (s.background = '#112233'))).toBe('Background colour');
    expect(mutate((s) => (s.page = 2))).toBe('Page 3');

    // Turning a cropped picture still labels the step as Rotate even when crop is cleared together.
    const cropped = clone(base);
    cropped.crop = { x: 10, y: 10, w: 300, h: 200 };
    const rotatedAfterCrop = clone(cropped);
    rotatedAfterCrop.turn = 90;
    rotatedAfterCrop.crop = null;
    expect(describeChange(cropped, rotatedAfterCrop)).toBe('Rotate');

    // Clearing page straightening without changing angle labels Scan clean-up.
    const withSheet = clone(base);
    withSheet.sheet = [
      { x: 0.1, y: 0.1 },
      { x: 0.9, y: 0.1 },
      { x: 0.9, y: 0.9 },
      { x: 0.1, y: 0.9 },
    ];
    const clearedSheet = clone(withSheet);
    clearedSheet.sheet = null;
    expect(describeChange(withSheet, clearedSheet)).toBe('Scan clean-up');
  });

  it('jumps backward and forward to every step with identical states and operation lists', () => {
    const s0 = studio.fresh('jpeg', false);
    const s1 = clone(s0);
    s1.turn = 90;
    const s2 = clone(s1);
    s2.flipH = true;
    const s3 = clone(s2);
    s3.crop = { x: 40, y: 20, w: 400, h: 300 };
    const s4 = clone(s3);
    s4.adjust.contrast = 25;
    const s5 = clone(s4);
    s5.size = { w: 320, h: 240 };
    const s6 = clone(s5);
    s6.format = 'webp';

    const expectedStates = [s0, s1, s2, s3, s4, s5, s6];
    const expectedLabels = ['Original', 'Rotate', 'Flip', 'Crop', 'Adjustments', 'Resize', 'Format'];
    const expectedOps = expectedStates.map((st) => studio.operations(st));

    let h = createHistory(s0);
    for (const next of expectedStates.slice(1)) {
      const committed = commitHistory(h, next);
      expect(committed.changed).toBe(true);
      h = committed.history;
    }

    expect(listHistory(h).map((step) => step.label)).toEqual(expectedLabels);

    // Jump backward and forward across every index in non-sequential order.
    for (const target of [0, 4, 1, 6, 2, 5, 3, 0, 6]) {
      const jumped = jumpHistory(h, target);
      expect(jumped.snapshot).not.toBeNull();
      h = jumped.history;

      const restored = JSON.parse(jumped.snapshot!) as Studio;
      expect(restored).toEqual(expectedStates[target]);
      expect(studio.operations(restored)).toEqual(expectedOps[target]);

      const steps = listHistory(h);
      expect(steps.map((step) => step.label)).toEqual(expectedLabels);
      expect(steps.filter((step) => step.state === 'current').map((step) => step.index)).toEqual([target]);
      expect(steps.filter((step) => step.state === 'past').length).toBe(target);
      expect(steps.filter((step) => step.state === 'future').length).toBe(expectedStates.length - 1 - target);
    }

    // Out-of-bounds or current-index jumps are no-ops.
    expect(jumpHistory(h, 6).snapshot).toBeNull();
    expect(jumpHistory(h, -1).snapshot).toBeNull();
    expect(jumpHistory(h, 7).snapshot).toBeNull();
    expect(jumpHistory(h, 1.5).snapshot).toBeNull();
  });

  it('keeps undo, redo, reset, and new commits seamless after jumping', () => {
    const s0 = studio.fresh('png', true);
    const s1 = clone(s0);
    s1.turn = 90;
    const s2 = clone(s1);
    s2.adjust.brightness = 20;
    const s3 = clone(s2);
    s3.format = 'webp';

    let h = createHistory(s0);
    const first = h.current.snapshot;
    h = commitHistory(h, s1).history;
    h = commitHistory(h, s2).history;
    h = commitHistory(h, s3).history;

    // Jump to step 1 (Rotate), then undo to Original and redo all the way to Format.
    h = jumpHistory(h, 1).history;
    expect(JSON.parse(h.current.snapshot)).toEqual(s1);

    const u0 = undoHistory(h);
    expect(u0.snapshot).not.toBeNull();
    h = u0.history;
    expect(JSON.parse(h.current.snapshot)).toEqual(s0);
    expect(undoHistory(h).snapshot).toBeNull();

    for (const expected of [s1, s2, s3]) {
      const r = redoHistory(h);
      expect(r.snapshot).not.toBeNull();
      h = r.history;
      expect(JSON.parse(h.current.snapshot)).toEqual(expected);
      expect(studio.operations(JSON.parse(h.current.snapshot) as Studio)).toEqual(studio.operations(expected));
    }
    expect(redoHistory(h).snapshot).toBeNull();

    // Jump to step 2 (Adjustments), then commit a new edit: future (Format) is discarded.
    h = jumpHistory(h, 2).history;
    const sBranch = clone(s2);
    sBranch.flipV = true;
    h = commitHistory(h, sBranch).history;
    expect(listHistory(h).map((s) => s.label)).toEqual(['Original', 'Rotate', 'Adjustments', 'Flip']);
    expect(h.future).toHaveLength(0);

    // Reset appends a Reset step and can be undone cleanly.
    const reset = resetHistory(h, first);
    expect(reset.snapshot).toBe(first);
    h = reset.history;
    expect(listHistory(h).map((s) => s.label)).toEqual(['Original', 'Rotate', 'Adjustments', 'Flip', 'Reset']);
    expect(JSON.parse(h.current.snapshot)).toEqual(s0);

    const afterUndoReset = undoHistory(h);
    expect(JSON.parse(afterUndoReset.snapshot!)).toEqual(sBranch);
  });

  it('caps past history at MAX_HISTORY while preserving labels and jump consistency', () => {
    const base = studio.fresh('jpeg', false);
    let h = createHistory(base);
    for (let i = 1; i <= MAX_HISTORY + 5; i++) {
      const next = clone(base);
      next.adjust.brightness = i;
      h = commitHistory(h, next).history;
    }
    expect(h.past).toHaveLength(MAX_HISTORY);
    const steps = listHistory(h);
    expect(steps).toHaveLength(MAX_HISTORY + 1);
    const jumped = jumpHistory(h, 0);
    expect(jumped.snapshot).not.toBeNull();
    expect(jumped.history.future).toHaveLength(MAX_HISTORY);
  });
});

describe('ImageStudio history UI', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.candidate.mockReturnValue(makeDraft());
  });

  it('keeps an edit made after undo when Redo is pressed before the change settles', async () => {
    let candidate!: () => { steps: ReturnType<typeof studio.operations> };
    mocks.candidate.mockImplementation((build: typeof candidate) => {
      candidate = build;
      return makeDraft();
    });
    const tab = { id: 'hist-fast', title: file.name, kind: 'document' as const, session: makeSession(), file, mode: 'rotate' };
    const w = shallowMount(ImageStudio, { props: { tab } });
    try {
      const byText = (text: string) => w.findAll('button').find((b) => b.text().trim() === text)!;
      await byText('Right').trigger('click');
      await w.get('button.history-btn').trigger('click');
      await w.get('.history-step').trigger('click');
      await w.get('button.history-btn').trigger('click');
      await byText('Mirror').trigger('click');
      await w.get('button[aria-label="Redo"]').trigger('click');
      expect(candidate().steps.some((op) => op.op === 'flip' && op.axis === 'horizontal')).toBe(true);
      expect(candidate().steps.some((op) => op.op === 'rotate')).toBe(false);
      await w.get('button.history-btn').trigger('click');
      expect(w.findAll('.history-step').map((b) => b.get('.clip').text())).toEqual(['Original', 'Flip']);
      expect(w.findAll('.history-step').filter((b) => b.attributes('tabindex') !== '-1')).toHaveLength(1);
    } finally {
      w.unmount();
    }
  });

  it('lists named undo steps, jumps directly to any step, and matches expected operations', async () => {
    let getCandidateArgs: (() => { steps: ReturnType<typeof studio.operations> }) | undefined;
    mocks.candidate.mockImplementation((build: () => { steps: ReturnType<typeof studio.operations> }) => {
      getCandidateArgs = build;
      return makeDraft();
    });

    const tab = {
      id: 'hist-tab',
      title: file.name,
      kind: 'document' as const,
      session: makeSession(),
      file,
      mode: 'rotate',
    };
    const w = shallowMount(ImageStudio, { props: { tab }, attachTo: document.body });
    try {
      const originalOps = getCandidateArgs!().steps;

      const historyBtn = () => w.get('button.history-btn');
      const buttonByText = (text: string) => w.findAll('button').find((b) => b.text().trim() === text)!;

      // Initially only Original exists.
      expect(historyBtn().attributes('aria-expanded')).toBe('false');
      await historyBtn().trigger('click');
      expect(historyBtn().attributes('aria-expanded')).toBe('true');
      expect(w.findAll('.history-step').map((b) => b.find('.clip').text())).toEqual(['Original']);
      expect(w.find('.history-step[aria-current="step"]').find('.clip').text()).toBe('Original');

      // Close via Escape and verify focus returns to history button.
      await w.get('.history-menu').trigger('keydown', { key: 'Escape' });
      await flushPromises();
      expect(historyBtn().attributes('aria-expanded')).toBe('false');
      expect(document.activeElement).toBe(historyBtn().element);

      // Step 1: Rotate right.
      await buttonByText('Right').trigger('click');
      await flushPromises();
      const rotatedOps = getCandidateArgs!().steps;
      expect(rotatedOps.some((op) => op.op === 'rotate' && op.degrees === 90)).toBe(true);

      // Commit via opening/closing history so each discrete step is recorded without waiting 450ms.
      await historyBtn().trigger('click');
      await historyBtn().trigger('click');

      // Step 2: Mirror horizontally.
      await buttonByText('Mirror').trigger('click');
      await flushPromises();
      const flippedOps = getCandidateArgs!().steps;
      expect(flippedOps.some((op) => op.op === 'flip' && op.axis === 'horizontal')).toBe(true);

      await historyBtn().trigger('click');
      await historyBtn().trigger('click');

      // Step 3: Change format to PNG in Export panel.
      imageEdits.get('hist-tab')!.showExport();
      await flushPromises();
      await buttonByText('PNG').trigger('click');
      await flushPromises();
      const pngOps = getCandidateArgs!().steps;
      expect(pngOps.at(-1)).toMatchObject({ op: 'encode', format: 'png' });

      // Open history list and verify all 4 named steps appear in order.
      await historyBtn().trigger('click');
      await flushPromises();
      const stepButtons = () => w.findAll('.history-step');
      expect(stepButtons().map((b) => b.find('.clip').text())).toEqual(['Original', 'Rotate', 'Flip', 'Format']);
      expect(stepButtons()[3]!.attributes('aria-current')).toBe('step');

      // Keyboard navigation across steps with ArrowUp, Home, End.
      await w.get('.history-menu').trigger('keydown', { key: 'Home' });
      expect(document.activeElement).toBe(stepButtons()[0]!.element);
      await w.get('.history-menu').trigger('keydown', { key: 'ArrowDown' });
      expect(document.activeElement).toBe(stepButtons()[1]!.element);
      await w.get('.history-menu').trigger('keydown', { key: 'End' });
      expect(document.activeElement).toBe(stepButtons()[3]!.element);

      // Jump straight back to step 1 (Rotate).
      await stepButtons()[1]!.trigger('click');
      await flushPromises();
      expect(getCandidateArgs!().steps).toEqual(rotatedOps);
      expect(stepButtons()[1]!.attributes('aria-current')).toBe('step');
      expect(w.get('button[aria-label="Undo"]').attributes('disabled')).toBeUndefined();
      expect(w.get('button[aria-label="Redo"]').attributes('disabled')).toBeUndefined();
      expect(tab.session.dirty).toBe(true);

      // Jump straight back to Original.
      await stepButtons()[0]!.trigger('click');
      await flushPromises();
      expect(getCandidateArgs!().steps).toEqual(originalOps);
      expect(tab.session.dirty).toBe(false);
      expect(imageEdits.get('hist-tab')?.changed()).toBe(false);
      expect(w.get('button[aria-label="Undo"]').attributes('disabled')).toBeDefined();
      expect(w.get('button[aria-label="Redo"]').attributes('disabled')).toBeUndefined();

      // Jump straight forward to step 3 (Format).
      await stepButtons()[3]!.trigger('click');
      await flushPromises();
      expect(getCandidateArgs!().steps).toEqual(pngOps);
      expect(tab.session.dirty).toBe(true);
      expect(w.get('button[aria-label="Redo"]').attributes('disabled')).toBeDefined();

      // Undo via toolbar button goes to step 2 (Flip), then Redo goes back to step 3 (Format).
      await w.get('button[aria-label="Undo"]').trigger('click');
      await flushPromises();
      expect(getCandidateArgs!().steps).toEqual(flippedOps);
      await w.get('button[aria-label="Redo"]').trigger('click');
      await flushPromises();
      expect(getCandidateArgs!().steps).toEqual(pngOps);

      // Reset adds a Reset step and restores original operations.
      await w.get('button[aria-label="Reset"]').trigger('click');
      await flushPromises();
      expect(getCandidateArgs!().steps).toEqual(originalOps);
      expect(tab.session.dirty).toBe(false);
      if (historyBtn().attributes('aria-expanded') === 'false') {
        await historyBtn().trigger('click');
        await flushPromises();
      }
      expect(w.findAll('.history-step').map((b) => b.find('.clip').text())).toEqual([
        'Original',
        'Rotate',
        'Flip',
        'Format',
        'Reset',
      ]);
    } finally {
      w.unmount();
    }
  });
});
