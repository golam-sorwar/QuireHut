import { mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, describe, expect, it } from 'vitest';
import {
  DRAW_COLOURS,
  addStroke,
  clampNotesFontSize,
  clampNotesScrollSpeed,
  clearStrokes,
  createDrawState,
  drawAvailable,
  enterDrawMode,
  leaveDrawMode,
  notesExclusionNotice,
  undoStroke,
  type DrawStroke,
} from '@/capture/draw/draw';
import DrawWindow from '@/capture/draw/DrawWindow.vue';
import NotesWindow from '@/capture/notes/NotesWindow.vue';

const sampleStroke: DrawStroke = {
  id: 's1',
  tool: 'pen',
  colour: DRAW_COLOURS[0],
  width: 3,
  points: [
    { x: 10, y: 10 },
    { x: 40, y: 30 },
  ],
};

const arrowStroke: DrawStroke = {
  id: 's2',
  tool: 'arrow',
  colour: DRAW_COLOURS[1],
  width: 3,
  points: [
    { x: 20, y: 20 },
    { x: 100, y: 60 },
  ],
};

const boxStroke: DrawStroke = {
  id: 's3',
  tool: 'box',
  colour: DRAW_COLOURS[0],
  width: 3,
  points: [
    { x: 50, y: 50 },
    { x: 120, y: 90 },
  ],
};

let wrapper: VueWrapper | undefined;

afterEach(() => {
  wrapper?.unmount();
  wrapper = undefined;
  document.body.innerHTML = '';
});

describe('draw helpers', () => {
  it('offers exactly two clear drawing colours', () => {
    expect(DRAW_COLOURS).toEqual(['#ef4444', '#2563eb']);
    expect(DRAW_COLOURS).toHaveLength(2);
  });

  it('starts inactive and cleanly enters and leaves drawing mode', () => {
    const initial = createDrawState();
    expect(initial.active).toBe(false);
    expect(initial.tool).toBe('pen');
    expect(initial.colour).toBe(DRAW_COLOURS[0]);
    expect(initial.strokes).toEqual([]);

    const entered = enterDrawMode(initial);
    expect(entered.active).toBe(true);

    const left = leaveDrawMode(entered);
    expect(left.active).toBe(false);
    expect(entered.active).toBe(true);
  });

  it('adds, undoes, and clears strokes without mutating previous states', () => {
    const state = createDrawState({ active: true });
    const withOne = addStroke(state, sampleStroke);
    const withTwo = addStroke(withOne, arrowStroke);

    expect(state.strokes).toHaveLength(0);
    expect(withOne.strokes).toHaveLength(1);
    expect(withTwo.strokes).toHaveLength(2);

    const afterUndo = undoStroke(withTwo);
    expect(afterUndo.strokes).toHaveLength(1);
    expect(afterUndo.strokes[0]?.id).toBe('s1');
    expect(withTwo.strokes).toHaveLength(2);

    const afterClear = clearStrokes(withTwo);
    expect(afterClear.strokes).toEqual([]);
    expect(afterClear.active).toBe(true);
    expect(afterClear.tool).toBe(withTwo.tool);
    expect(undoStroke(afterClear).strokes).toEqual([]);
  });

  it('reports drawing unavailable when click-through overlays are unsupported', () => {
    expect(drawAvailable({ clickThroughSupported: true })).toEqual({ available: true, reason: '' });

    const unsupported = drawAvailable({ clickThroughSupported: false });
    expect(unsupported.available).toBe(false);
    expect(unsupported.reason.toLowerCase()).toContain('click-through');
  });

  it('clamps speaker notes font size and scroll speed and warns when not excluded', () => {
    expect(clampNotesFontSize(-10)).toBe(12);
    expect(clampNotesFontSize(Number.NaN)).toBe(18);
    expect(clampNotesFontSize(22.4)).toBe(22);
    expect(clampNotesFontSize(120)).toBe(48);

    expect(clampNotesScrollSpeed(-50)).toBe(0);
    expect(clampNotesScrollSpeed(Number.POSITIVE_INFINITY)).toBe(0);
    expect(clampNotesScrollSpeed(64.6)).toBe(65);
    expect(clampNotesScrollSpeed(999)).toBe(200);

    expect(notesExclusionNotice(true)).toBe('');
    const warning = notesExclusionNotice(false);
    expect(warning.length).toBeGreaterThan(0);
    expect(warning.toLowerCase()).toContain('appear in your recording');
  });
});

describe('DrawWindow.vue', () => {
  it('lets clicks pass through when inactive and hides controls when unavailable', async () => {
    wrapper = mount(DrawWindow, {
      attachTo: document.body,
      props: {
        active: false,
        available: true,
        initialStrokes: [sampleStroke],
      },
    });

    const surface = wrapper.get('svg.draw-surface');
    expect((surface.element as SVGElement).style.pointerEvents).toBe('none');
    expect(wrapper.find('[role="toolbar"]').exists()).toBe(false);
    expect(wrapper.findAll('.draw-stroke')).toHaveLength(1);

    await wrapper.setProps({ available: false, active: true, unavailableReason: 'Click-through is not available here.' });
    expect(wrapper.find('svg.draw-surface').exists()).toBe(false);
    expect(wrapper.find('[role="toolbar"]').exists()).toBe(false);
    expect(wrapper.get('[role="status"]').text()).toBe('Click-through is not available here.');
  });

  it('leaves drawing mode on Escape, bar action, and tray prop change', async () => {
    wrapper = mount(DrawWindow, {
      attachTo: document.body,
      props: { active: true, available: true },
    });

    const surface = wrapper.get('svg.draw-surface');
    expect((surface.element as SVGElement).style.pointerEvents).toBe('auto');

    // Escape leaves draw mode and emits exit.
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    await wrapper.vm.$nextTick();
    expect(wrapper.emitted('exit')).toHaveLength(1);
    expect((wrapper.get('svg.draw-surface').element as SVGElement).style.pointerEvents).toBe('none');

    // Re-enter via tray/host prop update, then leave via Exit bar button.
    await wrapper.setProps({ active: false });
    await wrapper.setProps({ active: true });
    expect((wrapper.get('svg.draw-surface').element as SVGElement).style.pointerEvents).toBe('auto');
    await wrapper.get('button[aria-label="Exit drawing"]').trigger('click');
    expect(wrapper.emitted('exit')).toHaveLength(2);
    expect((wrapper.get('svg.draw-surface').element as SVGElement).style.pointerEvents).toBe('none');

    // Re-enter then leave via tray action setting active to false.
    await wrapper.setProps({ active: false });
    await wrapper.setProps({ active: true });
    expect((wrapper.get('svg.draw-surface').element as SVGElement).style.pointerEvents).toBe('auto');
    await wrapper.setProps({ active: false });
    expect((wrapper.get('svg.draw-surface').element as SVGElement).style.pointerEvents).toBe('none');
  });

  it('renders pen, arrow, and box strokes with two colours, undo, and clear', async () => {
    wrapper = mount(DrawWindow, {
      attachTo: document.body,
      props: {
        active: true,
        available: true,
        initialStrokes: [sampleStroke, arrowStroke, boxStroke],
      },
    });

    const colourButtons = wrapper.findAll('button.draw-colour');
    expect(colourButtons).toHaveLength(2);
    expect(colourButtons.map((button) => button.attributes('data-colour'))).toEqual([...DRAW_COLOURS]);

    expect(wrapper.find('g[data-tool="pen"] path').exists()).toBe(true);
    expect(wrapper.find('g[data-tool="arrow"] line').exists()).toBe(true);
    expect(wrapper.find('g[data-tool="arrow"] polyline').exists()).toBe(true);
    expect(wrapper.find('g[data-tool="box"] rect').exists()).toBe(true);

    await wrapper.get('button[aria-label="Undo"]').trigger('click');
    const afterUndo = wrapper.emitted('update:strokes')?.[0]?.[0] as DrawStroke[];
    expect(afterUndo).toHaveLength(2);

    await wrapper.get('button[aria-label="Clear"]').trigger('click');
    const afterClear = wrapper.emitted('update:strokes')?.[1]?.[0] as DrawStroke[];
    expect(afterClear).toEqual([]);
    expect(wrapper.get('button[aria-label="Undo"]').attributes('disabled')).toBeDefined();
    expect(wrapper.get('button[aria-label="Clear"]').attributes('disabled')).toBeDefined();
  });
});

describe('NotesWindow.vue', () => {
  it('shows exclusion warning when capture exclusion is unavailable and hides it otherwise', async () => {
    wrapper = mount(NotesWindow, {
      props: {
        title: 'Demo script',
        text: 'Welcome to the walkthrough.',
        canExcludeFromCapture: false,
      },
    });

    expect(wrapper.get('[role="alert"]').text()).toBe(notesExclusionNotice(false));
    expect(wrapper.get('.notes-title').text()).toBe('Demo script');
    expect(wrapper.get('.notes-body').text()).toBe('Welcome to the walkthrough.');

    await wrapper.setProps({ canExcludeFromCapture: true });
    expect(wrapper.find('[role="alert"]').exists()).toBe(false);
  });

  it('controls font size, clamps scroll speed, toggles auto-scroll, and emits close', async () => {
    wrapper = mount(NotesWindow, {
      props: {
        text: 'Line one\nLine two\nLine three',
        canExcludeFromCapture: true,
        fontSize: 18,
        scrollSpeed: 0,
      },
    });

    await wrapper.get('button[aria-label="Increase font size"]').trigger('click');
    expect(wrapper.emitted('update:fontSize')?.[0]).toEqual([20]);
    expect((wrapper.get('.notes-body').element as HTMLElement).style.fontSize).toBe('20px');

    const fontSlider = wrapper.get('input[aria-label="Font size"]');
    await fontSlider.setValue('80');
    expect(wrapper.get('[data-testid="font-size-value"]').text()).toBe('48 px');

    const speedSlider = wrapper.get('input[aria-label="Scroll speed"]');
    await speedSlider.setValue('150');
    expect(wrapper.emitted('update:scrollSpeed')?.[0]).toEqual([150]);
    expect(wrapper.get('[data-testid="scroll-speed-value"]').text()).toBe('150 px/s');

    const toggle = wrapper.get('button[aria-label="Toggle auto-scroll"]');
    expect(toggle.attributes('aria-pressed')).toBe('false');
    await toggle.trigger('click');
    expect(toggle.attributes('aria-pressed')).toBe('true');

    await speedSlider.setValue('0');
    expect(toggle.attributes('aria-pressed')).toBe('false');

    await wrapper.get('button[aria-label="Close speaker notes"]').trigger('click');
    expect(wrapper.emitted('close')).toHaveLength(1);
  });
});
