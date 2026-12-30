import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';
import { AppError } from '@/lib/bridge';
import ShotStage from '@/capture/shot/ShotStage.vue';

const calls = vi.hoisted(() => ({ shot: vi.fn(), picker: vi.fn() }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  native: true,
  nativeCaptureShot: calls.shot,
}));
vi.mock('@/lib/capture', async (real) => ({
  ...(await real<typeof import('@/lib/capture')>()),
  takePicture: calls.picker,
}));

beforeEach(() => {
  calls.shot.mockReset();
  calls.picker.mockReset();
});

function stage() {
  const takes = { registerTake: vi.fn(), copyTake: vi.fn() };
  const show = vi.fn();
  const w = mount(ShotStage, {
    props: {
      host: {},
      sink: { drop: vi.fn() },
      can: { picture: '', record: '', microphone: '', sound: '', area: '' },
      nativeCaps: { nativeScreenshot: true },
      shotSource: 'area',
      selectedDisplay: 1,
      delay: 0,
      includePointer: false,
      includeShadow: false,
      hideWindowOnShot: true,
      autoCopyShot: false,
      canTakeShot: true,
      takes,
      show,
    } as never,
  });
  return { w, takes, show };
}

it('takes the picture with the system picker when the Mac has not allowed screen recording', async () => {
  calls.shot.mockRejectedValue(new AppError({ code: 'permissionDenied' }));
  const file = { handle: 'h', name: 'Screen picture.png' };
  calls.picker.mockResolvedValue({ take: 'a1', file });
  const { w, takes, show } = stage();
  await w.get('[data-testid="take-picture"]').trigger('click');
  await flushPromises();
  expect(takes.registerTake).toHaveBeenCalledWith(expect.objectContaining({ take: 'a1', status: 'unsaved' }));
  expect(show).toHaveBeenCalledWith(file, 'a1', false);
  w.unmount();
});

it('says that nothing was taken and why, instead of staying silent', async () => {
  calls.shot.mockRejectedValue(new AppError({ code: 'permissionDenied' }));
  calls.picker.mockRejectedValue(new DOMException('no', 'NotAllowedError'));
  const { w, takes } = stage();
  await w.get('[data-testid="take-picture"]').trigger('click');
  await flushPromises();
  const said = w.get('[data-testid="shot-problem"]').text();
  expect(said).toContain('No picture was taken.');
  expect(said).toContain('open QuireHut again');
  expect(takes.registerTake).not.toHaveBeenCalled();
  w.unmount();
});

it('stays quiet when the person cancels', async () => {
  calls.shot.mockResolvedValue(null);
  const { w } = stage();
  await w.get('[data-testid="take-picture"]').trigger('click');
  await flushPromises();
  expect(calls.picker).not.toHaveBeenCalled();
  expect(w.find('[data-testid="shot-problem"]').exists()).toBe(false);
  w.unmount();
});
