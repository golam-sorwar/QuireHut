import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  CAMERA_CORNERS,
  CAMERA_SIZES,
  CAMERA_SIZE_ORDER,
  DEFAULT_CAMERA_CONFIG,
  cameraChunkErrorOutcome,
  cameraCornerPosition,
  cameraStartOffsetMs,
  describeCameraStatus,
  type CameraConfig,
} from '@/capture/camera/camera';
import CameraWindow from '@/capture/camera/CameraWindow.vue';

let wrapper: VueWrapper | undefined;
let originalMediaDevices: PropertyDescriptor | undefined;
let originalSrcObject: PropertyDescriptor | undefined;

function setMediaDevices(value: MediaDevices | undefined) {
  Object.defineProperty(navigator, 'mediaDevices', {
    configurable: true,
    writable: true,
    value,
  });
}

beforeEach(() => {
  originalMediaDevices = Object.getOwnPropertyDescriptor(navigator, 'mediaDevices');
  originalSrcObject = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, 'srcObject');
  setMediaDevices(undefined);
  Object.defineProperty(HTMLMediaElement.prototype, 'srcObject', { configurable: true, writable: true, value: null });
});

afterEach(() => {
  wrapper?.unmount();
  wrapper = undefined;
  document.body.innerHTML = '';
  if (originalMediaDevices) {
    Object.defineProperty(navigator, 'mediaDevices', originalMediaDevices);
  } else {
    Reflect.deleteProperty(navigator as unknown as Record<string, unknown>, 'mediaDevices');
  }
  if (originalSrcObject) {
    Object.defineProperty(HTMLMediaElement.prototype, 'srcObject', originalSrcObject);
  } else {
    Reflect.deleteProperty(HTMLMediaElement.prototype as unknown as Record<string, unknown>, 'srcObject');
  }
});

describe('camera helpers', () => {
  it('computes start offset and clamps negative values to zero', () => {
    expect(cameraStartOffsetMs(1000, 1340)).toBe(340);
    expect(cameraStartOffsetMs(1000, 1000)).toBe(0);
    expect(cameraStartOffsetMs(1500, 1200)).toBe(0);
    expect(cameraStartOffsetMs(Number.NaN, 1200)).toBe(0);
    expect(cameraStartOffsetMs(1000, Number.POSITIVE_INFINITY)).toBe(0);
  });

  it('defines the four camera frame sizes', () => {
    expect(CAMERA_SIZES).toEqual({ s: 120, m: 180, l: 240, xl: 320 });
    expect(CAMERA_SIZE_ORDER).toEqual(['s', 'm', 'l', 'xl']);
    expect(DEFAULT_CAMERA_CONFIG).toEqual({
      shape: 'round',
      size: 'm',
      corner: 'bottom-right',
      mirror: true,
    });
  });

  it('places the camera in all four corners on standard and offset monitors', () => {
    const standard = { x: 0, y: 0, width: 1920, height: 1080 };
    expect(cameraCornerPosition('top-left', standard, CAMERA_SIZES.s)).toEqual({ x: 16, y: 16 });
    expect(cameraCornerPosition('top-right', standard, CAMERA_SIZES.m)).toEqual({ x: 1920 - 180 - 16, y: 16 });
    expect(cameraCornerPosition('bottom-left', standard, CAMERA_SIZES.l)).toEqual({ x: 16, y: 1080 - 240 - 16 });
    expect(cameraCornerPosition('bottom-right', standard, CAMERA_SIZES.xl, 24)).toEqual({
      x: 1920 - 320 - 24,
      y: 1080 - 320 - 24,
    });

    const offset = { x: -1440, y: -120, width: 1440, height: 900 };
    expect(cameraCornerPosition('top-left', offset, CAMERA_SIZES.m)).toEqual({ x: -1424, y: -104 });
    expect(cameraCornerPosition('top-right', offset, CAMERA_SIZES.m)).toEqual({ x: -196, y: -104 });
    expect(cameraCornerPosition('bottom-left', offset, CAMERA_SIZES.m)).toEqual({ x: -1424, y: 584 });
    expect(cameraCornerPosition('bottom-right', offset, CAMERA_SIZES.m)).toEqual({ x: -196, y: 584 });
  });

  it('describes refused and unplugged states calmly and preserves the main recording', () => {
    expect(describeCameraStatus('idle')).toBeTruthy();
    expect(describeCameraStatus('ready')).toBeTruthy();
    expect(describeCameraStatus('recording')).toBeTruthy();

    const refusedText = describeCameraStatus('refused');
    expect(refusedText.toLowerCase()).toContain('refused');
    expect(refusedText.toLowerCase()).toContain('main recording');
    expect(refusedText.toLowerCase()).toContain('whole');

    const unpluggedText = describeCameraStatus('unplugged');
    expect(unpluggedText.toLowerCase()).toContain('unplugged');
    expect(unpluggedText.toLowerCase()).toContain('main recording');
    expect(unpluggedText.toLowerCase()).toContain('whole');
  });

  it('stops only the camera on chunk errors so an active main recording stays whole', () => {
    const duringMain = cameraChunkErrorOutcome(true);
    expect(duringMain.keepMainRecording).toBe(true);
    expect(duringMain.stopCamera).toBe(true);
    expect(duringMain.message.toLowerCase()).toContain('main recording');
    expect(duringMain.message.toLowerCase()).toContain('whole');

    const withoutMain = cameraChunkErrorOutcome(false);
    expect(withoutMain.keepMainRecording).toBe(false);
    expect(withoutMain.stopCamera).toBe(true);
    expect(withoutMain.message).toBeTruthy();
  });
});

describe('CameraWindow.vue', () => {
  it('mounts cleanly when navigator.mediaDevices is unavailable', async () => {
    wrapper = mount(CameraWindow, { attachTo: document.body });
    await flushPromises();

    expect(wrapper.find('.frame.round').exists()).toBe(true);
    expect(wrapper.text()).toContain('Camera unavailable');
    for (const button of wrapper.findAll('button')) {
      expect(button.attributes('aria-label')?.trim().length).toBeGreaterThan(0);
    }
  });

  it('switches shape, all four sizes, mirror toggle and all four corners', async () => {
    wrapper = mount(CameraWindow, {
      attachTo: document.body,
      props: { config: { ...DEFAULT_CAMERA_CONFIG } },
    });
    await flushPromises();

    await wrapper.get('button[aria-label="Square camera frame"]').trigger('click');
    expect(wrapper.find('.frame.square').exists()).toBe(true);

    for (const size of CAMERA_SIZE_ORDER) {
      const px = CAMERA_SIZES[size];
      await wrapper.get(`button[aria-label$="(${px} px)"]`).trigger('click');
      const style = wrapper.get('.frame').attributes('style') ?? '';
      expect(style).toContain(`width: ${px}px`);
      expect(style).toContain(`height: ${px}px`);
    }

    expect(wrapper.get('video').classes()).toContain('mirrored');
    await wrapper.get('button[aria-label="Mirror camera preview"]').trigger('click');
    expect(wrapper.get('video').classes()).not.toContain('mirrored');

    for (const corner of CAMERA_CORNERS) {
      const labelCorner = corner.replace('-', ' ');
      await wrapper.get(`button[aria-label="Place camera in ${labelCorner} corner"]`).trigger('click');
    }

    const updates = wrapper.emitted('update:config') as [CameraConfig][];
    expect(updates.at(-1)?.[0]).toEqual({
      shape: 'square',
      size: 'xl',
      corner: 'bottom-right',
      mirror: false,
    });
  });

  it('emits close from the close button and Escape key', async () => {
    wrapper = mount(CameraWindow, { attachTo: document.body });
    await flushPromises();

    await wrapper.get('button[aria-label="Close camera preview"]').trigger('click');
    await wrapper.get('.camera-window').trigger('keydown', { key: 'Escape' });
    expect(wrapper.emitted('close')).toHaveLength(2);
  });

  it('shows calm recovery notices when status is refused or unplugged', async () => {
    wrapper = mount(CameraWindow, {
      attachTo: document.body,
      props: { status: 'refused', recordingMain: true },
    });
    await flushPromises();
    expect(wrapper.get('[role="status"]').text()).toBe(describeCameraStatus('refused'));

    await wrapper.setProps({ status: 'unplugged' });
    await flushPromises();
    expect(wrapper.get('[role="status"]').text()).toBe(describeCameraStatus('unplugged'));
  });

  it('leaves the main recording whole when camera permission is refused or a track ends', async () => {
    const getUserMedia = vi.fn().mockRejectedValue(Object.assign(new Error('denied'), { name: 'NotAllowedError' }));
    setMediaDevices({ getUserMedia } as unknown as MediaDevices);

    wrapper = mount(CameraWindow, {
      attachTo: document.body,
      props: { status: 'recording', recordingMain: true },
    });
    await flushPromises();
    expect(wrapper.get('[role="status"]').text()).toBe(cameraChunkErrorOutcome(true).message);
    wrapper.unmount();

    const listeners = new Map<string, () => void>();
    const track = {
      stop: vi.fn(),
      addEventListener: vi.fn((event: string, cb: () => void) => listeners.set(event, cb)),
      removeEventListener: vi.fn((event: string) => listeners.delete(event)),
    };
    const stream = {
      getTracks: () => [track],
      getVideoTracks: () => [track],
    };
    setMediaDevices({ getUserMedia: vi.fn().mockResolvedValue(stream) } as unknown as MediaDevices);

    wrapper = mount(CameraWindow, {
      attachTo: document.body,
      props: { status: 'recording', recordingMain: true },
    });
    await flushPromises();

    listeners.get('ended')?.();
    await flushPromises();

    expect(track.stop).toHaveBeenCalledTimes(1);
    expect(wrapper.get('[role="status"]').text()).toBe(cameraChunkErrorOutcome(true).message);
  });
});
