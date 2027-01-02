import { flushPromises, shallowMount } from '@vue/test-utils';
import { ref } from 'vue';
import { beforeEach, expect, it, vi } from 'vitest';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { OutputFile } from '@/bindings/OutputFile';
import type { Operation } from '@/bindings/Operation';
import type { Session } from '@/bindings/Session';
import type { Shown } from '@/lib/clip';
import StudioCompare from '@/components/StudioCompare.vue';
import CompareSplit from '@/components/CompareSplit.vue';
import ClipPreview from '@/components/ClipPreview.vue';
import CompressView from '@/views/CompressView.vue';
import ImageStudio from '@/views/ImageStudio.vue';
import { imageEdits } from '@/lib/store';

const mocks = vi.hoisted(() => ({ call: vi.fn(), brief: vi.fn(), candidate: vi.fn() }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: mocks.call,
  draw: vi.fn(async () => ({})),
}));
vi.mock('@/lib/clip', async (real) => ({ ...(await real<typeof import('@/lib/clip')>()), brief: mocks.brief }));
vi.mock('@/lib/candidate', () => ({ useCandidate: mocks.candidate }));

const info: Session['info'] = {
  type: 'image',
  width: 60,
  height: 50,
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
const file: OpenedFile = { handle: 'source', name: 'test.jpg', revision: 'r', bytes: 1000, info, error: null };
const output = (handle: string, size = 123): OutputFile => ({
  handle,
  name: file.name,
  saved: false,
  facts: { bytes: size, warnings: [], pages: null, quality: null, width: 60, height: 50, unchanged: false },
});
const session = (handle: string): Session => ({
  session: handle,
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
const draft = () => ({
  output: ref<OutputFile | null>(output('draft')),
  working: ref(false),
  error: ref(null),
  saving: ref(false),
  touch: vi.fn(),
  stop: vi.fn(),
  ready: ref(true),
  save: vi.fn(async (): Promise<OutputFile | null> => output('saved')),
});
beforeEach(() => {
  vi.clearAllMocks();
  mocks.candidate.mockReturnValue(draft());
  mocks.call.mockImplementation(async (op, arg) => {
    if (op === 'useOutput') return { handle: 'opened-' + arg.handle };
    if (op === 'open') return session(arg.handle);
  });
});

it('compares only matching drafts and releases the session of a late result', async () => {
  let finish!: (s: Session) => void;
  const normal = mocks.call.getMockImplementation()!;
  mocks.call.mockImplementation(async (op, arg) =>
    op === 'open' && arg.handle === 'opened-old'
      ? new Promise<Session>((resolve) => {
          finish = resolve;
        })
      : normal(op, arg),
  );
  const w = shallowMount(StudioCompare, {
    global: { stubs: { KeepAlive: false } },
    props: { file, extras: [], steps: [], output: output('old') },
  });
  try {
    await flushPromises();
    await w.setProps({ output: output('new', 765) });
    await flushPromises();
    finish(session('late'));
    await flushPromises();
    const compare = w.getComponent(CompareSplit);
    expect(compare.props('after')).toMatchObject({ label: 'Export preview', session: 'opened-new', note: '765 B' });
    expect(compare.props('before').label).toBe('Edited, before encoding');
    expect(mocks.call).toHaveBeenCalledWith('close', { session: 'late' });
    expect(mocks.call).toHaveBeenCalledWith('forget', { handles: ['opened-old'] });
    await w.setProps({ output: null });
    expect(compare.props('after')).toBeNull();
    expect(mocks.call).toHaveBeenCalledWith('close', { session: 'opened-new' });
    mocks.call.mockRejectedValueOnce(new Error('missing'));
    await w.setProps({ output: output('bad') });
    await flushPromises();
    expect(w.find('[role="alert"]').exists()).toBe(true);
    expect(compare.props('after')).toBeNull();
    await w.setProps({ output: output('retry') });
    await flushPromises();
    expect(compare.props('after')?.session).toBe('opened-retry');
  } finally {
    w.unmount();
  }
});

it('hides obsolete compression sizes and pixels while calculating the next draft', async () => {
  const d = draft();
  mocks.candidate.mockReturnValue(d);
  const w = shallowMount(CompressView, { props: { files: [file] } });
  try {
    await flushPromises();
    const compare = w.getComponent(CompareSplit);
    expect(compare.props('before').label).toBe('Original');
    expect(compare.props('after')?.session).toBe('opened-draft');
    d.working.value = true;
    d.ready.value = false;
    await flushPromises();
    expect(compare.props('after')).toBeNull();
    expect(w.text()).toContain('Updating preview');
    expect(w.text()).not.toContain('123 B');
    expect(w.get('button.primary').attributes('disabled')).toBeDefined();
    d.output.value = output('next', 345);
    d.working.value = false;
    d.ready.value = true;
    await flushPromises();
    expect(compare.props('after')).toMatchObject({ session: 'opened-next', note: '345 B' });
  } finally {
    w.unmount();
  }
});

it('offers a matte and keeps the transformation after saving a clear cutout of an opaque photo', async () => {
  const d = draft();
  d.save.mockImplementationOnce(async () => null);
  mocks.candidate.mockReturnValue(d);
  const tab = { id: 'img', title: file.name, kind: 'document' as const, session: session('src'), file, mode: 'cutout' };
  const w = shallowMount(ImageStudio, { props: { tab } });
  try {
    const button = (name: string) => w.findAll('button').find((b) => b.text().includes(name))!;
    await button('Remove a green or blue wall').trigger('click');
    imageEdits.get('img')!.showExport();
    await flushPromises();
    expect(w.text()).toContain('JPG fills transparent areas');
    expect(w.find('colour-field-stub').exists()).toBe(true);
    await button('Save a copy').trigger('click');
    await flushPromises();
    expect(tab.session.dirty).toBe(true);
    await button('Save a copy').trigger('click');
    await flushPromises();
    expect(tab.session.dirty).toBe(false);
    expect(imageEdits.get('img')?.changed()).toBe(true);
    w.getComponent({ name: 'SizeLimit' }).vm.$emit('update:modelValue', 199999);
    await flushPromises();
    expect(w.getComponent({ name: 'SizeLimit' }).props('modelValue')).toBe(199999);
    await button('PNG').trigger('click');
    expect(w.text()).not.toContain('fills transparent areas');
    expect(w.text()).toContain('This format can’t guarantee');
    expect(w.get('button.primary').attributes('disabled')).toBeDefined();
    expect(w.getComponent({ name: 'SizeLimit' }).props('modelValue')).toBe(199999);
    await button('Use lossy WebP').trigger('click');
    expect(w.text()).not.toContain('This format can’t guarantee');
    expect(w.getComponent({ name: 'SizeLimit' }).props('modelValue')).toBe(199999);
    expect(w.get('button.primary').attributes('disabled')).toBeUndefined();
    await button('Reset').trigger('click');
    expect(imageEdits.get('img')?.changed()).toBe(false);
  } finally {
    w.unmount();
  }
  expect(imageEdits.has('img')).toBe(false);
});

it('keeps a recovered scan unsaved through reset and cancelled save until a matching copy is saved', async () => {
  const d = draft();
  d.save.mockResolvedValueOnce(null);
  mocks.candidate.mockReturnValue(d);
  const scan = { ...file, name: 'Scanned page 001.png', info: { ...info, format: 'png' } };
  const tab = {
    id: 'scan',
    title: scan.name,
    kind: 'document' as const,
    session: { ...session('scan'), name: scan.name, info: scan.info, dirty: true },
    file: scan,
    mode: 'export',
  };
  const w = shallowMount(ImageStudio, { props: { tab } });
  try {
    const click = (name: string) =>
      w
        .findAll('button')
        .find((b) => b.text().includes(name))!
        .trigger('click');
    const reset = w.get<HTMLButtonElement>('button[aria-label="Reset"]');
    expect(reset.element.disabled).toBe(true);
    await click('JPG');
    expect(imageEdits.get(tab.id)?.changed()).toBe(true);
    expect(reset.element.disabled).toBe(false);
    await reset.trigger('click');
    expect(reset.element.disabled).toBe(true);
    expect(imageEdits.get(tab.id)?.changed()).toBe(false);
    expect(tab.session.dirty).toBe(true);
    await click('Save a copy');
    await flushPromises();
    expect(tab.session.dirty).toBe(true);
    let finish!: (result: OutputFile) => void;
    d.save.mockImplementationOnce(() => new Promise((resolve) => (finish = resolve)));
    await click('Save a copy');
    await click('JPG');
    finish(output('earlier'));
    await flushPromises();
    expect(tab.session.dirty).toBe(true);
    await click('Save a copy');
    await flushPromises();
    expect(tab.session.dirty).toBe(false);
    expect(reset.element.disabled).toBe(false);
    await reset.trigger('click');
    expect(reset.element.disabled).toBe(true);
    expect(tab.session.dirty).toBe(true);
    await click('JPG');
    expect(tab.session.dirty).toBe(false);
  } finally {
    w.unmount();
  }
});

it('previews a video track without known dimensions and offers a fallback when only audio plays', async () => {
  const movie = { ...file, name: 'movie.flv', info: { type: 'media', details: { videoTracks: 1, width: 0 } } } as OpenedFile;
  mocks.call.mockResolvedValueOnce([]);
  const w = shallowMount(ClipPreview, {
    props: { modelValue: {}, file: movie, video: true, locked: false, batch: false, range: true, cuts: false, request: null },
  });
  try {
    expect(w.find('video').exists()).toBe(true);
    expect(mocks.call).toHaveBeenCalledWith(
      'lookAtMedia',
      expect.objectContaining({ ask: expect.objectContaining({ look: 'film' }) }),
    );
    await w.get('video').trigger('loadedmetadata');
    expect(w.text()).toContain('Prepare a preview');
  } finally {
    w.unmount();
  }
});

it('uses only effective media targets and drops superseded sample work', async () => {
  const audio = { ...file, name: 'test.wav', info: { type: 'media', details: { duration: 10 } } } as OpenedFile;
  const settings = { format: 'mp3', limit: 550 };
  const request = (maxBytes?: number, extras: OpenedFile[] = []) => ({
    step: { op: 'media', format: maxBytes ? 'mp3' : 'flac', settings: { maxBytes } } as Operation,
    extras,
  });
  let finish!: (s: Shown) => void;
  const release = vi.fn();
  const result = { url: '/ffmedia/example', bytes: 200, release };
  mocks.brief
    .mockImplementationOnce(
      () =>
        new Promise<Shown>((resolve) => {
          finish = resolve;
        }),
    )
    .mockResolvedValue(result);
  const w = shallowMount(ClipPreview, {
    props: {
      modelValue: settings,
      file: audio,
      video: false,
      locked: false,
      batch: false,
      range: true,
      cuts: false,
      request: request(500),
    },
  });
  try {
    const start = () =>
      w
        .findAll('button')
        .find((b) => b.text() === 'Try 5 seconds')!
        .trigger('click');
    expect(w.text()).toContain('Target 500 B');
    await start();
    await w.setProps({ request: request(500, [file]) });
    finish(result);
    await flushPromises();
    expect(release).toHaveBeenCalledOnce();
    expect(w.text()).not.toContain('About 400 B');
    await start();
    await flushPromises();
    expect(w.text()).toContain('Estimated full file from sample');
    expect(w.text()).toContain('About 400 B');
    await w.setProps({ request: request(), modelValue: { ...settings, format: 'flac' } });
    expect(w.text()).not.toContain('Target');
    expect(w.text()).not.toContain('550 B');
    expect(release).toHaveBeenCalledTimes(2);
  } finally {
    w.unmount();
  }
});

it('hides the previous result while a different file loads and releases a late handle', async () => {
  const { default: ResultPreview } = await import('@/components/ResultPreview.vue');
  const get = vi
    .spyOn(HTMLCanvasElement.prototype, 'getContext')
    .mockReturnValue({ putImageData: vi.fn() } as unknown as CanvasRenderingContext2D);
  vi.stubGlobal('ImageData', class {});
  let finish!: (f: { handle: string }) => void;
  const late = new Promise<{ handle: string }>((resolve) => {
    finish = resolve;
  });
  const w = shallowMount(ResultPreview, { props: { outputs: [output('a'), { ...output('b'), name: 'other.jpg' }] } });
  try {
    await flushPromises();
    expect((w.get('canvas').element as HTMLCanvasElement).style.display).not.toBe('none');
    mocks.call.mockImplementationOnce(() => late);
    await w.get('button[aria-label="Next file"]').trigger('click');
    expect(w.get('canvas').attributes('aria-label')).toContain('other.jpg');
    expect((w.get('canvas').element as HTMLCanvasElement).style.display).toBe('none');
  } finally {
    w.unmount();
    get.mockRestore();
    vi.unstubAllGlobals();
  }
  finish({ handle: 'late-b' });
  await flushPromises();
  expect(mocks.call).toHaveBeenCalledWith('forget', { handles: ['late-b'] });
});

it('links to a page over the margin only when the pages are on the screen', async () => {
  const { default: PrintPreview } = await import('@/markdown/PrintPreview.vue');
  const { Desk } = await import('@/lib/markdown/desk');
  const d = { ...draft(), output: ref<OutputFile | null>(null), make: vi.fn(), job: vi.fn(() => 'job') };
  mocks.candidate.mockReturnValue(d);
  let finish!: (s: Session) => void;
  const normal = mocks.call.getMockImplementation()!;
  mocks.call.mockImplementation(async (op, arg) =>
    op === 'open' ? new Promise<Session>((resolve) => (finish = resolve)) : normal(op, arg),
  );
  const state = { version: 1, guessed: false, undo: false, redo: false };
  const frame = { parts: [], headings: [], diagnostics: [], meta: [], state };
  const desk = new Desk({ session: 's', name: 'a.md', folder: null, saved: true, text: '# Wide', frame } as never);
  const turned = vi.spyOn(Element.prototype, 'scrollIntoView').mockImplementation(() => {});
  const w = shallowMount(PrintPreview, { props: { desk, visible: true } });
  try {
    await flushPromises();
    const made = output('pages');
    made.facts.warnings = [{ code: 'md-overflow', detail: 'page 2: text (line 14)' }];
    d.output.value = made;
    await flushPromises();
    // The pages are still being opened. A link to one of them would do nothing.
    expect(finish).toBeDefined();
    expect(w.find('[aria-label="Over the margin"]').exists()).toBe(false);
    expect(w.find('.over-edge').exists()).toBe(false);
    const page = { width: 600, height: 800, rotation: 0, label: null };
    finish({ ...session('pages'), info: { type: 'pdf', pages: [page, page] } as never });
    await flushPromises();
    // Only the tile whose content runs past the page carries the band, named by the same words.
    const bands = w.findAll('.over-edge');
    expect(bands).toHaveLength(1);
    expect(bands[0]!.attributes('aria-label')).toBe('Over the margin: Text');
    await w.get('[aria-label="Over the margin"] button').trigger('click');
    expect(turned).toHaveBeenCalledTimes(1);
    expect((turned.mock.contexts[0] as Element).getAttribute('label')).toBe('Page 2');
  } finally {
    w.unmount();
    turned.mockRestore();
  }
});

it('tells in words what is over the margin when the pages cannot be shown', async () => {
  const { default: PrintPreview } = await import('@/markdown/PrintPreview.vue');
  const { Desk } = await import('@/lib/markdown/desk');
  const d = { ...draft(), output: ref<OutputFile | null>(null), make: vi.fn(), job: vi.fn(() => 'job') };
  mocks.candidate.mockReturnValue(d);
  const normal = mocks.call.getMockImplementation()!;
  mocks.call.mockImplementation(async (op, arg) => {
    if (op === 'open') throw Error('The pages could not be opened.');
    return normal(op, arg);
  });
  const state = { version: 1, guessed: false, undo: false, redo: false };
  const frame = { parts: [], headings: [], diagnostics: [], meta: [], state };
  const desk = new Desk({ session: 's', name: 'a.md', folder: null, saved: true, text: '# Wide', frame } as never);
  const w = shallowMount(PrintPreview, { props: { desk, visible: true } });
  try {
    await flushPromises();
    const made = output('pages');
    made.facts.warnings = [{ code: 'md-overflow', detail: 'page 2: text (line 14)' }];
    d.output.value = made;
    await flushPromises();
    // No page is on the screen, so there is no link to one. The words say it instead.
    expect(w.find('[aria-label="Over the margin"]').exists()).toBe(false);
    expect(w.get('.note').text()).toContain('Something reaches over the margin of a page');
  } finally {
    w.unmount();
  }
});

it('keeps privacy covers through rotation and blocks protected Batch handoff', async () => {
  let wish!: () => { steps: Operation[] };
  mocks.candidate.mockImplementation((build: typeof wish) => {
    wish = build;
    return draft();
  });
  const tab = { id: 'covered', title: file.name, kind: 'document' as const, session: session('covered'), file, mode: 'mark' };
  const w = shallowMount(ImageStudio, { props: { tab } });
  try {
    const click = (name: string) =>
      w
        .findAll('button')
        .find((b) => b.text().trim() === name)!
        .trigger('click');
    await click('Add an area');
    await w.get('button[aria-label="Rotate"]').trigger('click');
    await click('Right');
    expect(wish().steps).toContainEqual({ op: 'obscure', mode: 'opaque', areas: [{ x: 20, y: 21, w: 10, h: 18 }] });
    expect(wish().steps).toContainEqual({ op: 'metadata', policy: 'strip' });
    await click('Use these settings on many images');
    expect(w.getComponent({ name: 'ModalDialog' }).props('title')).toBe('Save this picture separately');
    expect(wish().steps.some((o) => o.op === 'obscure')).toBe(true);
  } finally {
    w.unmount();
  }
});

it('keeps the settled output while locking a layer and recomputes when hiding it', async () => {
  const d = draft();
  mocks.candidate.mockReturnValue(d);
  const tab = { id: 'layers', title: file.name, kind: 'document' as const, session: session('layers'), file, mode: 'mark' };
  const w = shallowMount(ImageStudio, { props: { tab } });
  try {
    await w.get('button[aria-label="Text"]').trigger('click');
    await w
      .findAll('button')
      .find((b) => b.text() === 'Add text')!
      .trigger('click');
    const stack = w.getComponent({ name: 'ImageLayers' });
    d.touch.mockClear();
    stack.vm.$emit('edit', stack.props('active'), 'locked');
    await flushPromises();
    expect(d.touch).not.toHaveBeenCalled();
    stack.vm.$emit('edit', stack.props('active'), 'hidden');
    await flushPromises();
    expect(d.touch).toHaveBeenCalledTimes(1);
    await w.get('button[aria-label="Undo"]').trigger('click');
    expect(stack.props('rows')[0].item.layer.hidden).toBe(false);
  } finally {
    w.unmount();
  }
});
