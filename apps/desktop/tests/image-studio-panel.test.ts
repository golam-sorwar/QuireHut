import { flushPromises, shallowMount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Session } from '@/bindings/Session';
import ImageStudio from '@/views/ImageStudio.vue';

const mocks = vi.hoisted(() => ({ call: vi.fn(), draw: vi.fn() }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: mocks.call,
  draw: mocks.draw,
}));
vi.mock('@/lib/candidate', () => ({
  useCandidate: () => ({
    output: { value: null },
    error: { value: null },
    working: { value: false },
    saving: { value: false },
    touch: vi.fn(),
    save: vi.fn(),
    ready: { value: false },
  }),
}));
vi.mock('@/lib/shortcuts', () => ({
  hint: () => '',
  useShortcuts: () => undefined,
  useVisible: () => ({ value: true }),
}));
vi.mock('@/lib/store', async (real) => ({
  ...(await real<typeof import('@/lib/store')>()),
  imageEdits: new Map(),
  settings: { sizes: [], suggestOpenActions: false },
  handoff: { value: null },
  showBatch: vi.fn(),
  saveSettings: vi.fn(async () => undefined),
  notify: vi.fn(),
  report: vi.fn(),
}));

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
function session(): Session {
  return {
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
  };
}

function mount(mode = '') {
  return shallowMount(ImageStudio, {
    props: {
      tab: { id: 'tab-1', kind: 'document', title: 'photo.jpg', session: session(), file, mode },
    },
    global: {
      stubs: { teleport: true },
    },
  });
}

const selected = (w: ReturnType<typeof mount>) =>
  w
    .findAll('[role="tab"]')
    .filter((b) => b.attributes('aria-selected') === 'true')
    .map((b) => b.attributes('aria-label'));

describe('ImageStudio panel selection', () => {
  beforeEach(() => {
    mocks.call.mockReset();
    mocks.draw.mockReset();
    mocks.draw.mockResolvedValue({ width: 800, height: 600, data: new Uint8ClampedArray(4) });
  });

  it('opens a photo in Adjust when no panel is named', async () => {
    const w = mount('');
    await flushPromises();
    expect(selected(w)).toEqual(['Adjust']);
  });

  it('opens the named panel when a tool asks for it', async () => {
    for (const [mode, label] of [
      ['resize', 'Resize'],
      ['crop', 'Crop'],
      ['export', 'Export'],
      ['adjust', 'Adjust'],
    ] as const) {
      const w = mount(mode);
      await flushPromises();
      expect(selected(w)).toEqual([label]);
      w.unmount();
    }
  });

  it('holds backslash to peek at the original but not in a text field', async () => {
    const w = mount('');
    await flushPromises();
    mocks.draw.mockClear();

    window.dispatchEvent(new KeyboardEvent('keydown', { key: '\\' }));
    await flushPromises();
    expect(mocks.draw).toHaveBeenCalled();
    const peek = mocks.draw.mock.calls.at(-1)![1] as { steps: unknown[] };
    expect(peek.steps).toEqual([]);

    window.dispatchEvent(new KeyboardEvent('keyup', { key: '\\' }));
    await flushPromises();
    const after = mocks.draw.mock.calls.at(-1)![1] as { steps: unknown[] };
    expect(Array.isArray(after.steps)).toBe(true);

    mocks.draw.mockClear();
    const input = document.createElement('input');
    document.body.appendChild(input);
    input.dispatchEvent(new KeyboardEvent('keydown', { key: '\\', bubbles: true }));
    await flushPromises();
    expect(mocks.draw).not.toHaveBeenCalled();
    input.remove();
    w.unmount();
  });
});
