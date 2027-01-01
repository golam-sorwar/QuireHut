import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { CaptureSessionSnapshot } from '@/lib/bridge';
import CaptureController from '@/views/CaptureController.vue';

const bridge = vi.hoisted(() => ({ control: vi.fn(), state: vi.fn(), listen: vi.fn() }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  nativeCaptureControl: bridge.control,
  nativeCaptureState: bridge.state,
  onCaptureState: bridge.listen,
}));

const recording: CaptureSessionSnapshot = {
  sessionId: 'session-1',
  phase: 'recording',
  elapsedMs: 65_000,
  bytes: 1024,
  micOn: true,
  micMuted: false,
  computerAudio: 'off',
  cameraOn: false,
  drawMode: false,
  sourceLabel: 'Screen or window',
  controllerOpen: true,
  excludedFromCapture: false,
};
let push: (state: CaptureSessionSnapshot) => void;
let w: VueWrapper | undefined;

beforeEach(() => {
  bridge.control.mockReset().mockResolvedValue(undefined);
  bridge.state.mockReset().mockResolvedValue(recording);
  bridge.listen.mockReset().mockImplementation(async (handler: (state: CaptureSessionSnapshot) => void) => {
    push = handler;
    return () => {};
  });
});

afterEach(() => {
  w?.unmount();
  w = undefined;
  document.body.innerHTML = '';
});

async function show() {
  w = mount(CaptureController, { attachTo: document.body });
  await flushPromises();
  return w;
}

/** Happy DOM does not run a browser's default button action, so mirror it after the key event. */
async function press(button: ReturnType<VueWrapper['get']>, key = 'Enter') {
  const element = button.element as HTMLButtonElement;
  element.focus();
  expect(document.activeElement).toBe(element);
  const event = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true });
  element.dispatchEvent(event);
  if (!event.defaultPrevented) element.click();
  await flushPromises();
}

it('shows every recording action as a named symbol without opening a menu', async () => {
  const ui = await show();
  expect(ui.find('[role="menu"]').exists()).toBe(false);
  expect(ui.find('.popover').exists()).toBe(false);
  expect(ui.findAll('button').map((b) => b.text().trim())).toEqual(['', '', '', '', '']);
  const actions = ui.findAll('.controls button');
  expect(actions.map((b) => b.attributes('aria-label'))).toEqual(['Mute', 'Bookmark', 'Pause', 'Stop', 'Discard']);
  for (const action of actions) {
    expect(action.attributes('type')).toBe('button');
    expect(action.attributes('title')).toBeTruthy();
    expect(action.attributes('disabled')).toBeUndefined();
    expect(action.find('svg').exists()).toBe(true);
  }
  push({ ...recording, phase: 'paused', micMuted: true, elapsedMs: 70_000 });
  await flushPromises();
  expect(ui.findAll('.controls button').map((b) => b.attributes('aria-label'))).toEqual([
    'Unmute',
    'Bookmark',
    'Resume',
    'Stop',
    'Discard',
  ]);
});

it('reaches and activates every action by keyboard in one row', async () => {
  const ui = await show();
  const actions = () => ui.findAll('.controls button');
  for (const action of actions()) {
    expect(action.element.tagName).toBe('BUTTON');
    expect((action.element as HTMLButtonElement).tabIndex).toBe(0);
  }
  await press(actions()[0]!);
  expect(bridge.control).toHaveBeenLastCalledWith('toggle-mic', 'session-1');
  await press(actions()[1]!);
  expect(bridge.control).toHaveBeenLastCalledWith('bookmark', 'session-1');
  await press(actions()[2]!, ' ');
  expect(bridge.control).toHaveBeenLastCalledWith('pause', 'session-1');
  await press(actions()[3]!);
  expect(bridge.control).toHaveBeenLastCalledWith('stop', 'session-1');
});

it('asks once for discard in the same row and can keep the take by keyboard', async () => {
  const ui = await show();
  await press(ui.findAll('.controls button')[4]!);
  expect(bridge.control).not.toHaveBeenCalled();
  expect(ui.find('[role="dialog"]').exists()).toBe(false);
  expect(ui.find('[role="menu"]').exists()).toBe(false);
  const confirm = ui.get('[role="group"][aria-label="Confirm discard"]');
  expect(confirm.text()).toContain('Discard take?');
  expect(confirm.findAll('button').map((b) => [b.attributes('aria-label'), b.attributes('title')])).toEqual([
    ['Discard', 'Discard this recording'],
    ['Keep', 'Keep this recording'],
  ]);
  await press(confirm.findAll('button')[1]!);
  expect(bridge.control).not.toHaveBeenCalled();
  expect(ui.find('[role="group"][aria-label="Confirm discard"]').exists()).toBe(false);
  await press(ui.findAll('.controls button')[4]!);
  await press(ui.get('[role="group"][aria-label="Confirm discard"]').findAll('button')[0]!);
  expect(bridge.control).toHaveBeenCalledTimes(1);
  expect(bridge.control).toHaveBeenLastCalledWith('discard', 'session-1');
});
