import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { defineComponent, h } from 'vue';
import MarkLayer from '@/capture/marks/MarkLayer.vue';
import MarkView from '@/capture/marks/MarkView.vue';
import { useTakeWords } from '@/capture/words';
import { useTakes } from '@/capture/takes';
import { useCaptureSession } from '@/capture/session';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Sink } from '@/lib/capture';
import { settings } from '@/lib/store';
import { fresh, marks as studioMarks } from '@/lib/studio';
import {
  MAX_MARKS,
  MAX_TEXT_LENGTH,
  addHideArea,
  addLabel,
  addShape,
  buildMarkOperations,
  clampArea,
  clearMarks,
  createMarkHistory,
  emptyMarkState,
  parseMarks,
  removeHideArea,
  removeLabel,
  removeMarkAt,
  removeShape,
  serialiseMarks,
  setHideMode,
  updateHideArea,
  updateLabel,
  updateShape,
  type MarkState,
} from '@/capture/marks/marks';
import MarkOptions from '@/capture/marks/MarkOptions.vue';

const TAKE_ID = '000000000000000000000000000000ab';

let wrapper: VueWrapper | undefined;

afterEach(() => {
  wrapper?.unmount();
  wrapper = undefined;
  document.body.innerHTML = '';
});

function sampleState(): MarkState {
  return {
    hide: {
      mode: 'pixelate',
      areas: [{ x: 20, y: 30, w: 120, h: 60 }],
    },
    shapes: [
      {
        kind: 'arrow',
        points: [
          { x: 0.1, y: 0.2 },
          { x: 0.5, y: 0.6 },
        ],
        colour: '#d92d20',
        width: 0.008,
        fill: null,
        opacity: 1,
      },
      {
        kind: 'rectangle',
        points: [
          { x: 0.2, y: 0.2 },
          { x: 0.4, y: 0.4 },
        ],
        colour: '#0d5c36',
        width: 0.01,
        fill: '#0d5c36',
        opacity: 0.8,
      },
    ],
    labels: [
      {
        text: 'Check here',
        x: 0.5,
        y: 0.85,
        size: 0.07,
        colour: '#ffffff',
        opacity: 1,
        angle: 0,
        tile: false,
        bold: true,
      },
      {
        text: '   ',
        x: 0.2,
        y: 0.2,
        size: 0.05,
        colour: '#ffffff',
        opacity: 1,
        angle: 0,
        tile: false,
        bold: false,
      },
    ],
  };
}

describe('marks operations parity with Picture Studio', () => {
  it('emits identical operations to studio.ts marks() for the same hide areas, shapes and labels', () => {
    const shared = sampleState();
    const studio = fresh('png', true);
    studio.hide = { mode: shared.hide.mode, areas: shared.hide.areas.map((a) => ({ ...a })) };
    studio.shapes = shared.shapes.map((s) => ({ ...s, points: s.points.map((p) => ({ ...p })) }));
    studio.labels = shared.labels.map((l) => ({ ...l }));

    const fromShared = buildMarkOperations(shared);
    const fromStudio = studioMarks(studio);

    expect(fromShared).toEqual(fromStudio);
    expect(JSON.stringify(fromShared)).toBe(JSON.stringify(fromStudio));
    expect(fromShared).toHaveLength(4);
    expect(fromShared.map((op) => op.op)).toEqual(['obscure', 'shape-overlay', 'shape-overlay', 'text-overlay']);
  });
});

describe('serialiseMarks and parseMarks', () => {
  it('round-trips through MarkPlan JSON without losing mark fields', () => {
    const original = sampleState();
    const json = serialiseMarks(original);
    const parsedJson = JSON.parse(json) as { version: number; operations: unknown[] };

    expect(parsedJson.version).toBe(1);
    expect(parsedJson.operations).toHaveLength(4);

    const restored = parseMarks(json);
    expect(restored.hide).toEqual(original.hide);
    expect(restored.shapes).toEqual(original.shapes);
    // Blank whitespace-only labels are omitted by buildMarkOperations just like studio.ts.
    expect(restored.labels).toEqual([original.labels[0]!]);
    expect(buildMarkOperations(restored)).toEqual(buildMarkOperations(original));
  });

  it('drops hostile or corrupted JSON safely without throwing', () => {
    expect(parseMarks(null)).toEqual(emptyMarkState());
    expect(parseMarks(undefined)).toEqual(emptyMarkState());
    expect(parseMarks('')).toEqual(emptyMarkState());
    expect(parseMarks('{not json')).toEqual(emptyMarkState());
    expect(parseMarks('[]')).toEqual(emptyMarkState());
    expect(parseMarks(JSON.stringify({ version: 99, operations: [] }))).toEqual(emptyMarkState());

    const hostile = JSON.stringify({
      version: 1,
      operations: [
        { op: 'obscure', mode: 'explode', areas: [{ x: 0, y: 0, w: 10, h: 10 }] },
        {
          op: 'obscure',
          mode: 'blur',
          areas: [
            { x: -5, y: 0, w: 10, h: 10 },
            { x: 1, y: 2, w: 30, h: 40 },
          ],
        },
        { op: 'shape-overlay', kind: 'arrow', points: [{ x: 0.1, y: 0.2 }], colour: '#d92d20', width: 0.01 },
        {
          op: 'shape-overlay',
          kind: 'arrow',
          points: [
            { x: 0, y: 0 },
            { x: 1, y: 1 },
          ],
          colour: 'javascript:alert(1)',
          width: 0.01,
        },
        {
          op: 'shape-overlay',
          kind: 'ellipse',
          points: [
            { x: 0.1, y: 0.1 },
            { x: 0.4, y: 0.4 },
          ],
          colour: '#00ff00',
          width: 0.02,
          opacity: 0.5,
        },
        { op: 'text-overlay', text: 'x'.repeat(MAX_TEXT_LENGTH + 200), x: 0.5, y: 0.5, size: 0.05, colour: '#ffffff' },
        { op: 'unknown-op', foo: 'bar' },
      ],
    });
    const parsed = parseMarks(hostile);
    expect(parsed.hide).toEqual({ mode: 'blur', areas: [{ x: 1, y: 2, w: 30, h: 40 }] });
    expect(parsed.shapes).toHaveLength(1);
    expect(parsed.shapes[0]?.kind).toBe('ellipse');
    expect(parsed.labels).toHaveLength(1);
    expect(parsed.labels[0]?.text.length).toBe(MAX_TEXT_LENGTH);

    const many = JSON.stringify({
      version: 1,
      operations: Array.from({ length: MAX_MARKS + 25 }, () => ({
        op: 'shape-overlay',
        kind: 'line',
        points: [
          { x: 0, y: 0 },
          { x: 1, y: 1 },
        ],
        colour: '#112233',
        width: 0.01,
      })),
    });
    expect(parseMarks(many).shapes).toHaveLength(MAX_MARKS);
  });
});

describe('mark editing helpers and history', () => {
  it('supports adding, updating, removing and clearing shapes, labels and hide areas', () => {
    let state = emptyMarkState();
    state = addShape(state, {
      kind: 'rectangle',
      points: [
        { x: 0.1, y: 0.1 },
        { x: 0.5, y: 0.5 },
      ],
      colour: '#d92d20',
      width: 0.01,
      fill: null,
      opacity: 1,
    });
    state = updateShape(state, 0, { colour: '#0d5c36', fill: '#0d5c36' });
    expect(state.shapes[0]?.fill).toBe('#0d5c36');

    state = addLabel(state, {
      text: 'Note',
      x: 0.5,
      y: 0.5,
      size: 0.08,
      colour: '#ffffff',
      opacity: 1,
      angle: 0,
      tile: false,
      bold: true,
    });
    state = updateLabel(state, 0, { text: 'Updated' });
    expect(state.labels[0]?.text).toBe('Updated');

    state = addHideArea(state, { x: -10, y: 20, w: 999, h: 40 }, 200, 100);
    expect(state.hide.areas[0]).toEqual(clampArea({ x: -10, y: 20, w: 999, h: 40 }, 200, 100));
    state = updateHideArea(state, 0, { x: 10, y: 10, w: 50, h: 30 }, 200, 100);
    state = setHideMode(state, 'blur');
    expect(state.hide).toEqual({ mode: 'blur', areas: [{ x: 10, y: 10, w: 50, h: 30 }] });

    state = removeMarkAt(state, { kind: 'shape', index: 0 });
    expect(state.shapes).toHaveLength(0);
    state = removeLabel(state, 0);
    expect(state.labels).toHaveLength(0);
    state = removeHideArea(state, 0);
    expect(state.hide.areas).toHaveLength(0);

    state = addShape(state, sampleState().shapes[0]!);
    state = clearMarks(state);
    expect(state.shapes).toHaveLength(0);
    expect(state.hide.mode).toBe('blur');
    expect(removeShape(state, 5)).toBe(state);
  });

  it('auto-numbers steps and renumbers remaining steps when deleting step 2 of 4', () => {
    let s = emptyMarkState();
    for (let i = 0; i < 4; i++) {
      s = addShape(s, {
        kind: 'step',
        points: [
          { x: 0.1 + i * 0.2, y: 0.2 },
          { x: 0.15 + i * 0.2, y: 0.25 },
        ],
        colour: '#d92d20',
        width: 0.02,
        fill: '#d92d20',
        opacity: 1,
      });
    }
    expect(s.shapes.map((x) => x.text)).toEqual(['1', '2', '3', '4']);
    s = removeShape(s, 1);
    expect(s.shapes.map((x) => x.text)).toEqual(['1', '2', '3']);
    const roundTripped = parseMarks(serialiseMarks(s));
    expect(roundTripped.shapes.map((x) => x.text)).toEqual(['1', '2', '3']);
  });

  it('tracks undo and redo snapshots without leaking mutations', () => {
    const history = createMarkHistory(emptyMarkState(), 2);
    expect(history.canUndo()).toBe(false);
    expect(history.canRedo()).toBe(false);

    const first = addShape(emptyMarkState(), sampleState().shapes[0]!);
    history.push(first);
    const second = addShape(first, sampleState().shapes[1]!);
    history.push(second);
    const third = setHideMode(second, 'blur');
    history.push(third);

    expect(history.canUndo()).toBe(true);
    expect(history.undo()?.hide.mode).toBe('opaque');
    expect(history.undo()?.shapes).toHaveLength(1);
    // History cap of 2 keeps only the latest two prior states.
    expect(history.undo()).toBeNull();
    expect(history.canRedo()).toBe(true);
    expect(history.redo()?.shapes).toHaveLength(2);

    const branched = setHideMode(history.current(), 'pixelate');
    history.push(branched);
    expect(history.canRedo()).toBe(false);
    expect(history.current().hide.mode).toBe('pixelate');
  });
});

describe('MarkLayer.vue', () => {
  it('selects and deletes a mark from the keyboard and cancels drags on Escape', async () => {
    const initial = sampleState();
    wrapper = mount(MarkLayer, {
      attachTo: document.body,
      props: {
        shapes: initial.shapes,
        labels: initial.labels,
        hide: initial.hide,
        tool: 'select',
        selected: { kind: 'shape', index: 0 },
        imageWidth: 800,
        imageHeight: 600,
      },
    });

    expect(wrapper.findAll('[data-mark-kind="shape"]')).toHaveLength(2);
    expect(wrapper.findAll('[data-mark-kind="hide"]')).toHaveLength(1);
    expect(wrapper.findAll('[data-mark-kind="label"]')).toHaveLength(2);

    const region = wrapper.get('[role="region"][aria-label="Drawing area"]');
    await region.trigger('keydown', { key: 'Delete' });
    expect(wrapper.emitted('remove')?.[0]).toEqual([{ kind: 'shape', index: 0 }]);
    expect(wrapper.emitted('update:shapes')?.[0]).toEqual([[initial.shapes[1]]]);

    await wrapper.setProps({ tool: 'rectangle', selected: null });
    Object.defineProperty(region.element, 'getBoundingClientRect', {
      value: () => ({ left: 0, top: 0, width: 800, height: 600 }),
    });
    await region.trigger('pointerdown', { button: 0, clientX: 50, clientY: 50, pointerId: 1 });
    const sendPointer = (type: string, clientX: number, clientY: number, pointerId: number) => {
      const E = typeof PointerEvent === 'function' ? PointerEvent : MouseEvent;
      const ev = new E(type, { bubbles: true, cancelable: true, button: 0, clientX, clientY });
      Object.defineProperty(ev, 'pointerId', { value: pointerId });
      region.element.dispatchEvent(ev);
    };
    sendPointer('pointermove', 250, 180, 1);
    await flushPromises();
    expect(wrapper.find('.draft-shape').exists()).toBe(true);

    await region.trigger('keydown', { key: 'Escape' });
    expect(wrapper.find('.draft-shape').exists()).toBe(false);
    expect(wrapper.emitted('add-shape')).toBeUndefined();

    // Now complete a drag without Escape.
    await region.trigger('pointerdown', { button: 0, clientX: 40, clientY: 40, pointerId: 2 });
    sendPointer('pointermove', 240, 140, 2);
    sendPointer('pointerup', 240, 140, 2);
    await flushPromises();
    expect(wrapper.emitted('add-shape')).toHaveLength(1);
    expect(wrapper.emitted('add-shape')?.[0]?.[0]).toMatchObject({ kind: 'rectangle' });
  });
});

describe('MarkOptions.vue', () => {
  it('updates tool, colour, width, opacity, fill and hide mode controls', async () => {
    wrapper = mount(MarkOptions, {
      attachTo: document.body,
      props: {
        tool: 'rectangle',
        colour: '#d92d20',
        width: 0.008,
        fill: false,
        opacity: 1,
        hideMode: 'opaque',
        canUndo: true,
        canRedo: false,
        hasSelection: true,
        hasMarks: true,
      },
    });

    await wrapper.get('button[role="radio"][aria-label="Arrow"]').trigger('click');
    expect(wrapper.emitted('update:tool')?.[0]).toEqual(['arrow']);

    await wrapper.get('input[aria-label="Mark colour, code"]').setValue('#0d5c36');
    expect(wrapper.emitted('update:colour')?.[0]).toEqual(['#0d5c36']);

    await wrapper.get('button[role="switch"]').trigger('click');
    expect(wrapper.emitted('update:fill')?.[0]).toEqual([true]);

    const ranges = wrapper.findAll('input[type="range"]');
    await ranges[0]!.setValue('2');
    expect(wrapper.emitted('update:width')?.[0]).toEqual([0.02]);
    await ranges[1]!.setValue('75');
    expect(wrapper.emitted('update:opacity')?.[0]).toEqual([0.75]);

    await wrapper.get('button[aria-label="Undo"]').trigger('click');
    expect(wrapper.emitted('undo')).toHaveLength(1);

    await wrapper.get('button[aria-label="Remove selected mark"]').trigger('click');
    expect(wrapper.emitted('remove')).toHaveLength(1);

    await wrapper.get('button[aria-label="Clear all marks"]').trigger('click');
    expect(wrapper.emitted('clear')).toHaveLength(1);

    await wrapper.setProps({ tool: 'hide', hideMode: 'blur' });
    expect(wrapper.text()).toContain('Blurred or pixelated text can sometimes be recovered');
    await wrapper.get('button[role="radio"][aria-label="Solid"]').trigger('click');
    expect(wrapper.emitted('update:hideMode')?.[0]).toEqual(['opaque']);
  });
});

describe('MarkView.vue', () => {
  it('loads the preview handle, saves marks.json through the callback and closes cleanly', async () => {
    const saveMarks = vi.fn().mockResolvedValue(undefined);
    const initial = serialiseMarks(sampleState());
    wrapper = mount(MarkView, {
      attachTo: document.body,
      props: {
        take: TAKE_ID,
        initialMarks: initial,
        saveMarks,
      },
    });

    const img = wrapper.get('img');
    expect(img.attributes('src')).toContain(`take/${TAKE_ID}/original`);
    Object.defineProperty(img.element, 'naturalWidth', { value: 1920, configurable: true });
    Object.defineProperty(img.element, 'naturalHeight', { value: 1200, configurable: true });
    await img.trigger('load');

    await wrapper.get('button[role="radio"][aria-label="Hide"]').trigger('click');
    await wrapper.get('button[role="radio"][aria-label="Blur"]').trigger('click');
    expect(wrapper.text()).toContain('Unsaved changes');

    await wrapper.get('button[aria-label="Undo"]').trigger('click');
    await wrapper.get('button[aria-label="Redo"]').trigger('click');

    await wrapper.get('button[aria-label="Save marks"]').trigger('click');
    await flushPromises();

    expect(saveMarks).toHaveBeenCalledTimes(1);
    const [savedTake, savedJson] = saveMarks.mock.calls[0] as [string, string];
    expect(savedTake).toBe(TAKE_ID);
    expect(wrapper.emitted('save')?.[0]).toEqual([TAKE_ID, savedJson]);
    expect(parseMarks(savedJson).hide.mode).toBe('blur');
    const savedPlan = JSON.parse(savedJson) as { width: number; height: number };
    expect(savedPlan.width).toBe(1920);
    expect(savedPlan.height).toBe(1200);
    expect(wrapper.text()).toContain('Saved');

    await wrapper.get('button[aria-label="Close"]').trigger('click');
    expect(wrapper.emitted('close')).toHaveLength(1);
  });

  it('places a cover in full 2880x1800 coordinates, reloads it in the same place, and lets it move', async () => {
    const saveMarks = vi.fn().mockResolvedValue(undefined);
    wrapper = mount(MarkView, {
      attachTo: document.body,
      props: { take: TAKE_ID, saveMarks },
    });

    const img = wrapper.get('img');
    expect(img.attributes('src')).toContain(`take/${TAKE_ID}/original`);
    Object.defineProperty(img.element, 'naturalWidth', { value: 2880, configurable: true });
    Object.defineProperty(img.element, 'naturalHeight', { value: 1800, configurable: true });
    await img.trigger('load');

    const layer = wrapper.get('.mark-layer');
    vi.spyOn(layer.element, 'getBoundingClientRect').mockReturnValue({
      x: 0,
      y: 0,
      left: 0,
      top: 0,
      right: 1440,
      bottom: 900,
      width: 1440,
      height: 900,
      toJSON: () => ({}),
    });

    const E = typeof PointerEvent === 'function' ? PointerEvent : MouseEvent;
    await wrapper.get('button[role="radio"][aria-label="Hide"]').trigger('click');
    // Drag over the exact middle-right quadrant (50%..75% width, 50%..75% height -> 1440..2160, 900..1350 px).
    layer.element.dispatchEvent(new E('pointerdown', { clientX: 720, clientY: 450, button: 0 }));
    layer.element.dispatchEvent(new E('pointermove', { clientX: 1080, clientY: 675, button: 0 }));
    layer.element.dispatchEvent(new E('pointerup', { clientX: 1080, clientY: 675, button: 0 }));
    await flushPromises();

    await wrapper.get('button[aria-label="Save marks"]').trigger('click');
    await flushPromises();
    const [, savedJson] = saveMarks.mock.calls[0] as [string, string];
    const savedPlan = JSON.parse(savedJson) as {
      width: number;
      height: number;
      operations: Array<{ op: string; mode?: string; areas?: Array<{ x: number; y: number; w: number; h: number }> }>;
    };
    expect(savedPlan.width).toBe(2880);
    expect(savedPlan.height).toBe(1800);
    expect(savedPlan.operations[0]).toMatchObject({
      op: 'obscure',
      mode: 'opaque',
      areas: [{ x: 1440, y: 900, w: 720, h: 450 }],
    });

    // Reopen MarkView with the saved marks and verify exact position + drag move.
    wrapper.unmount();
    wrapper = mount(MarkView, {
      attachTo: document.body,
      props: { take: TAKE_ID, initialMarks: savedJson, saveMarks },
    });
    const img2 = wrapper.get('img');
    Object.defineProperty(img2.element, 'naturalWidth', { value: 2880, configurable: true });
    Object.defineProperty(img2.element, 'naturalHeight', { value: 1800, configurable: true });
    await img2.trigger('load');

    const layer2 = wrapper.get('.mark-layer');
    vi.spyOn(layer2.element, 'getBoundingClientRect').mockReturnValue({
      x: 0,
      y: 0,
      left: 0,
      top: 0,
      right: 1440,
      bottom: 900,
      width: 1440,
      height: 900,
      toJSON: () => ({}),
    });
    const hideGroup = wrapper.get('g[data-mark-kind="hide"][data-mark-index="0"]');
    const rect = hideGroup.get('rect');
    expect(rect.attributes('x')).toBe('1440');
    expect(rect.attributes('y')).toBe('900');
    expect(rect.attributes('width')).toBe('720');
    expect(rect.attributes('height')).toBe('450');

    await wrapper.get('button[role="radio"][aria-label="Select"]').trigger('click');
    hideGroup.element.dispatchEvent(new E('pointerdown', { clientX: 800, clientY: 500, button: 0 }));
    layer2.element.dispatchEvent(new E('pointermove', { clientX: 900, clientY: 550, button: 0 }));
    layer2.element.dispatchEvent(new E('pointerup', { clientX: 900, clientY: 550, button: 0 }));
    await flushPromises();

    await wrapper.get('button[aria-label="Save marks"]').trigger('click');
    await flushPromises();
    const [, movedJson] = saveMarks.mock.calls[1] as [string, string];
    const movedPlan = JSON.parse(movedJson) as {
      operations: Array<{ areas?: Array<{ x: number; y: number; w: number; h: number }> }>;
    };
    expect(movedPlan.operations[0]?.areas?.[0]).toEqual({ x: 1640, y: 1000, w: 720, h: 450 });
  });

  it('refuses unsafe take identifiers instead of building a path URL', () => {
    wrapper = mount(MarkView, {
      attachTo: document.body,
      props: { take: '../secret/path.png' },
    });
    expect(wrapper.find('img').exists()).toBe(false);
    expect(wrapper.text()).toContain('not available');
  });

  it('shows Undo and Redo only once, reports save errors, and asks before closing unsaved marks', async () => {
    const saveMarks = vi.fn().mockRejectedValueOnce(new Error('disk full')).mockResolvedValue(undefined);
    wrapper = mount(MarkView, {
      attachTo: document.body,
      props: { take: TAKE_ID, saveMarks },
    });
    expect(wrapper.findAll('button[aria-label="Undo"]')).toHaveLength(1);
    expect(wrapper.findAll('button[aria-label="Redo"]')).toHaveLength(1);

    const img = wrapper.get('img');
    Object.defineProperty(img.element, 'naturalWidth', { value: 1920, configurable: true });
    Object.defineProperty(img.element, 'naturalHeight', { value: 1080, configurable: true });
    await img.trigger('load');

    const layer = wrapper.get('.mark-layer');
    vi.spyOn(layer.element, 'getBoundingClientRect').mockReturnValue({
      x: 0,
      y: 0,
      left: 0,
      top: 0,
      right: 960,
      bottom: 540,
      width: 960,
      height: 540,
      toJSON: () => ({}),
    });
    const E = typeof PointerEvent === 'function' ? PointerEvent : MouseEvent;
    await wrapper.get('button[role="radio"][aria-label="Hide"]').trigger('click');
    layer.element.dispatchEvent(new E('pointerdown', { clientX: 100, clientY: 100, button: 0 }));
    layer.element.dispatchEvent(new E('pointermove', { clientX: 250, clientY: 200, button: 0 }));
    layer.element.dispatchEvent(new E('pointerup', { clientX: 250, clientY: 200, button: 0 }));
    await flushPromises();

    // Closing with unsaved changes asks first instead of emitting close.
    await wrapper.get('button[aria-label="Close"]').trigger('click');
    expect(wrapper.emitted('close')).toBeUndefined();
    expect(wrapper.find('.confirm-bar').exists()).toBe(true);
    await wrapper.find('.confirm-bar').get('button').trigger('click');
    expect(wrapper.find('.confirm-bar').exists()).toBe(false);

    // Failed save must NOT show Saved and must keep dirty state so close still asks.
    await wrapper.get('button[aria-label="Save marks"]').trigger('click');
    await flushPromises();
    expect(wrapper.text()).not.toContain('Saved');
    expect(wrapper.text()).toContain('Could not save marks');

    await wrapper.get('button[aria-label="Close"]').trigger('click');
    expect(wrapper.emitted('close')).toBeUndefined();
    expect(wrapper.find('.confirm-bar').exists()).toBe(true);
    await wrapper.find('.confirm-bar .btn.danger').trigger('click');
    expect(wrapper.emitted('close')).toHaveLength(1);
  });
});

describe('capture marks safety guards', () => {
  const makeFile = (handle: string, name = 'shot.png'): OpenedFile => ({
    handle,
    name,
    revision: '',
    bytes: 1000,
    info: null,
    error: null,
  });

  it('replaces the cached handle with the marked picture and never falls back to canvas on copy error', async () => {
    vi.restoreAllMocks();
    const bridge = await import('@/lib/bridge');
    const forgetMock = vi.spyOn(bridge, 'call').mockResolvedValue(null as never);
    const oldFile = makeFile('orig-handle-1');
    const markedFile = makeFile('marked-handle-2');
    const sink: Sink = {
      start: vi.fn(),
      piece: vi.fn(),
      keep: vi.fn(),
      save: vi.fn(),
      drop: vi.fn(),
      picture: vi.fn().mockResolvedValue(markedFile),
      copy: vi.fn().mockRejectedValue(new Error('marks invalid')),
    };
    const replacePicture = vi.fn();
    const forgetPicture = vi.fn();
    const fakeCanvas = { toBlob: vi.fn() } as unknown as HTMLCanvasElement;
    const pictureCanvas = vi.fn(() => fakeCanvas);

    let takesApi!: ReturnType<typeof useTakes>;
    const Host = defineComponent({
      setup() {
        const session = useCaptureSession({} as never, sink);
        takesApi = useTakes(sink, session, {
          openInspect: vi.fn(),
          openRecording: vi.fn(),
          setInspectMode: vi.fn(),
          closeTray: vi.fn(),
          forgetPicture,
          replacePicture,
          markPictureSaved: vi.fn(),
          pictureCanvas,
        });
        return () => h('div');
      },
    });
    wrapper = mount(Host);
    takesApi.registerTake({
      take: TAKE_ID,
      kind: 'screenshot',
      file: oldFile,
      status: 'unsaved',
      createdAt: 1,
      label: 'Shot',
      marksVersion: 0,
    });

    await takesApi.refreshMarkedPicture(TAKE_ID, 2);
    expect(takesApi.sessionTakes[0]?.file.handle).toBe('marked-handle-2');
    expect(takesApi.sessionTakes[0]?.marksVersion).toBe(2);
    expect(replacePicture).toHaveBeenCalledWith(TAKE_ID, markedFile);
    expect(forgetMock).toHaveBeenCalledWith('forget', { handles: ['orig-handle-1'] });

    // Copying must NOT touch the page canvas when sink.copy fails.
    await takesApi.copyTake(TAKE_ID, false);
    expect(pictureCanvas).not.toHaveBeenCalled();

    // Failing to fetch the marked picture forgets the handle and drops the open picture.
    (sink.picture as ReturnType<typeof vi.fn>).mockRejectedValueOnce(new Error('bad size'));
    await expect(takesApi.refreshMarkedPicture(TAKE_ID, 3)).rejects.toThrow('bad size');
    expect(forgetPicture).toHaveBeenCalledWith(TAKE_ID);
    expect(forgetMock).toHaveBeenCalledWith('forget', { handles: ['marked-handle-2'] });
  });

  it('sends the real marksVersion and tries each version only once when note rejects', async () => {
    vi.restoreAllMocks();
    const prevSearch = settings.capture.searchText;
    settings.capture.searchText = true;
    const bridge = await import('@/lib/bridge');
    const recogniseMock = vi.spyOn(bridge, 'call').mockImplementation(async (cmd) => {
      if (cmd === 'recognise') {
        return { page: 0, words: [{ text: 'hello', block: 0, line: 0, box: { x: 0, y: 0, w: 10, h: 10 } }] } as never;
      }
      return null as never;
    });
    const note = vi.fn().mockRejectedValue(new Error('input changed'));
    const markedFile = makeFile('marked-ocr-handle');
    const sink: Sink = {
      start: vi.fn(),
      piece: vi.fn(),
      keep: vi.fn(),
      save: vi.fn(),
      drop: vi.fn(),
      picture: vi.fn().mockResolvedValue(markedFile),
      note,
    };

    let takesApi!: ReturnType<typeof useTakes>;
    const Host = defineComponent({
      setup() {
        const session = useCaptureSession({} as never, sink);
        takesApi = useTakes(sink, session, {
          openInspect: vi.fn(),
          openRecording: vi.fn(),
          setInspectMode: vi.fn(),
          closeTray: vi.fn(),
          forgetPicture: vi.fn(),
          markPictureSaved: vi.fn(),
          pictureCanvas: () => null,
        });
        useTakeWords(sink, takesApi);
        return () => h('div');
      },
    });
    wrapper = mount(Host);
    takesApi.registerTake({
      take: TAKE_ID,
      kind: 'screenshot',
      file: makeFile('orig-ocr-handle'),
      status: 'unsaved',
      createdAt: 1,
      label: 'Shot',
      marksVersion: 3,
    });
    await flushPromises();
    await flushPromises();
    await new Promise((ok) => setTimeout(ok, 20));
    await flushPromises();

    // Must fetch marked picture, send real marksVersion 3, and run ONLY ONCE even though note rejected.
    expect(sink.picture).toHaveBeenCalledTimes(1);
    expect(note).toHaveBeenCalledTimes(1);
    expect(note.mock.calls[0]?.[2]).toMatchObject({ marksVersion: 3 });
    expect(recogniseMock.mock.calls.filter(([cmd]) => cmd === 'recognise')).toHaveLength(1);
    expect(recogniseMock).toHaveBeenCalledWith('forget', { handles: ['marked-ocr-handle'] });
    settings.capture.searchText = prevSearch;
  });
});
