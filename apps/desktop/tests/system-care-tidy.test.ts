import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import TidyDownloads from '@/components/system-care/storage/TidyDownloads.vue';
import TidyTransfer from '@/components/system-care/storage/TidyTransfer.vue';
import SpaceActions from '@/components/system-care/storage/SpaceActions.vue';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { settings } from '@/lib/store';
import { reviewAccess } from '@/lib/system-care/review';
import { transfers } from '@/lib/transfers';

const mocks = vi.hoisted(() => ({ call: vi.fn(), draw: vi.fn() }));
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), ...mocks }));
afterEach(() => {
  transfers.clear();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  vi.resetAllMocks();
});
const context: SystemCareContext = {
  tabId: 'test',
  revision: 1,
  folder: null,
  visible: true,
  error: '',
  busy: false,
  snapshot: null,
};
const doc = { id: 'one', name: 'Z.pdf', folder: 'Documents', bytes: 58, status: 'ready' };
const photo = { id: 'two', name: 'A.jpg', folder: 'Pictures', bytes: 131, status: 'ready' };
const reading = { plan: 'issued', items: [photo, doc], skipped: 5, limited: true };
const moved = { batch: 'saved', when: 12345, items: [{ ...doc, status: 'moved' }] };
async function click(w: VueWrapper, name: string) {
  const button = w.findAll('button').find((b) => b.text().includes(name));
  expect(button, name).toBeDefined();
  await button!.trigger('click');
  await flushPromises();
}

it.each([false, true])('offers Mac access before checking Downloads, history only %s', async (historyOnly) => {
  const permissions = vi.fn();
  const original = settings.careFolderChoice;
  settings.careFolderChoice = false;
  const w = mount(TidyDownloads, {
    props: {
      context: { ...context, snapshot: { platform: 'macos' } as NonNullable<SystemCareContext['snapshot']> },
      historyOnly,
    },
    global: { provide: { [reviewAccess as symbol]: permissions } },
  });
  try {
    await click(w, 'Review permissions');
    expect(permissions).toHaveBeenCalledOnce();
    expect(mocks.call).not.toHaveBeenCalled();
  } finally {
    w.unmount();
    settings.careFolderChoice = original;
  }
});

it('moves only explicitly reviewed IDs and lets the user return the same file', async () => {
  mocks.call
    .mockResolvedValueOnce(reading)
    .mockResolvedValueOnce(moved)
    .mockResolvedValueOnce({ ...moved, items: [{ ...doc, status: 'restored' }] });
  const w = mount(TidyDownloads, { props: { context } });
  expect(mocks.call).not.toHaveBeenCalled();
  await click(w, 'Choose files in Downloads');
  expect(w.text()).toContain('Partial list');
  expect(w.text()).toContain('5 entries skipped');
  expect(w.text()).toContain('Downloads → Downloads/Pictures');
  expect(w.findAll('input:checked')).toHaveLength(0);
  expect(w.findAll('bdi').map((b) => b.text())).toEqual(['Z.pdf', 'A.jpg']);
  await click(w, 'By name');
  expect(w.findAll('bdi').map((b) => b.text())).toEqual(['A.jpg', 'Z.pdf']);
  await w.get('input[aria-label="Move Z.pdf"]').setValue(true);
  await click(w, 'Review selection');
  expect(w.text()).not.toContain('A.jpg');
  expect(mocks.call).toHaveBeenCalledOnce();
  await click(w, 'Move 1 file');
  expect(mocks.call).toHaveBeenLastCalledWith('careTidyApply', { plan: 'issued', items: ['one'] });
  expect(w.emitted('changed')).toHaveLength(1);
  await click(w, 'Review undo');
  await w.get('input[aria-label="Return Z.pdf"]').setValue(true);
  await click(w, 'Review selection');
  expect(w.text()).toContain('Downloads/Documents → Downloads');
  await click(w, 'Return 1 file');
  expect(mocks.call).toHaveBeenLastCalledWith('careTidyUndo', { batch: 'saved', items: ['one'] });
  expect(w.emitted('changed')).toHaveLength(2);
  expect(w.text()).toContain('Returned');
  w.unmount();
});

it('keeps history on demand and refuses undo into a conflicting name', async () => {
  mocks.call.mockResolvedValueOnce({ batches: [{ ...moved, items: [...moved.items, { ...photo, status: 'conflict' }] }] });
  const w = mount(TidyDownloads, { props: { context, historyOnly: true } });
  expect(mocks.call).not.toHaveBeenCalled();
  expect(w.text()).not.toContain('Choose files');
  await click(w, 'Review Downloads moves');
  await click(w, 'Review undo');
  expect(w.text()).toContain('Name already in use');
  expect(w.get('input[aria-label="Return A.jpg"]').attributes('disabled')).toBeDefined();
  await w.get('input[aria-label="Return Z.pdf"]').setValue(true);
  await click(w, 'Review selection');
  await click(w, 'Cancel');
  expect(mocks.call.mock.calls).toEqual([['careTidyHistory']]);
  w.unmount();
});

it('discards a late preview and never exposes it to the next tab', async () => {
  let resolve!: (p: typeof reading) => void;
  mocks.call.mockReturnValueOnce(new Promise((r) => (resolve = r))).mockResolvedValue(null);
  const w = mount(TidyDownloads, { props: { context } });
  await click(w, 'Choose files in Downloads');
  await w.setProps({ context: { ...context, tabId: 'another' } });
  resolve(reading);
  await flushPromises();
  expect(w.text()).not.toContain('Z.pdf');
  expect(mocks.call).toHaveBeenLastCalledWith('careTidyDismiss', { plan: 'issued' });
  w.unmount();
});

it('keeps the preview, the selection, the open question and the receipt while another tab is in front', async () => {
  const hidden = { context: { ...context, visible: false } };
  let finish!: (reply: unknown) => void;
  const later = () => new Promise((resolve) => (finish = resolve));
  mocks.call.mockImplementation(later);
  const w = mount(TidyDownloads, { props: { context } });
  await click(w, 'Choose files in Downloads');
  await w.setProps(hidden);
  finish(reading);
  await flushPromises();
  await w.setProps({ context });
  await w.get('input[aria-label="Move Z.pdf"]').setValue(true);
  await click(w, 'Review selection');
  await w.setProps(hidden);
  await w.setProps({ context });
  await click(w, 'Move 1 file');
  await w.setProps(hidden);
  finish(moved);
  await flushPromises();
  await w.setProps({ context });
  expect(w.text()).toContain('Results in Downloads');
  expect(w.text()).toContain('Review undo');
  expect(mocks.call.mock.calls.map(([name]) => name)).toEqual(['careTidyPreview', 'careTidyApply']);
  w.unmount();
});

it('dismisses the one-use preview on cancellation and never retries a failed move', async () => {
  mocks.call
    .mockResolvedValueOnce(reading)
    .mockResolvedValueOnce(null)
    .mockResolvedValueOnce(reading)
    .mockRejectedValueOnce(new Error('expired'))
    .mockResolvedValue(null);
  const w = mount(TidyDownloads, { props: { context } });
  await click(w, 'Choose files in Downloads');
  await click(w, 'Cancel');
  expect(mocks.call).toHaveBeenLastCalledWith('careTidyDismiss', { plan: 'issued' });
  await click(w, 'Choose files in Downloads');
  await w.get('input[aria-label="Move Z.pdf"]').setValue(true);
  await click(w, 'Review selection');
  await click(w, 'Move 1 file');
  expect(w.text()).toContain('Check earlier moves');
  expect(mocks.call.mock.calls.filter(([name]) => name === 'careTidyApply')).toHaveLength(1);
  expect(w.text()).not.toContain('Z.pdf');
  w.unmount();
});

const plan = { files: 2, bytes: 189, needed: 189, taken: 0, present: 0, leftOutCount: 0, free: 400 };
const from = { grant: 'source', name: 'Chosen', folder: false };
const to = { grant: 'target', name: 'Drive', folder: true };
it('rechecks the destination, preserves originals and will not resubmit if refreshing Jobs failed', async () => {
  mocks.call
    .mockResolvedValueOnce(from)
    .mockResolvedValueOnce(to)
    .mockResolvedValueOnce(plan)
    .mockResolvedValueOnce({ ...plan, needed: 240, bytes: 240 })
    .mockResolvedValueOnce({ ...plan, needed: 240, bytes: 240 })
    .mockResolvedValueOnce('accepted')
    .mockRejectedValue(new Error('offline'));
  const w = mount(TidyTransfer, { props: { context } });
  await click(w, 'Choose files');
  await click(w, 'Choose destination');
  expect(w.text()).toContain('189 B');
  await click(w, 'Copy and verify');
  expect(w.text()).toContain('Review the updated totals');
  expect(mocks.call).not.toHaveBeenCalledWith('startTransfer', expect.anything());
  await click(w, 'Copy and verify');
  expect(mocks.call).toHaveBeenCalledWith('startTransfer', {
    request: { from: 'source', to: 'target', conflict: 'skip', remove: false, hidden: false },
  });
  expect(w.text()).toContain('Check Jobs');
  expect(w.text()).not.toContain('Copy and verify');
  w.unmount();
});

it('blocks copying to a full destination and keeps the choice behind another tab', async () => {
  mocks.call
    .mockResolvedValueOnce(from)
    .mockResolvedValueOnce(to)
    .mockResolvedValueOnce({ ...plan, free: 40 });
  const w = mount(TidyTransfer, { props: { context } });
  await click(w, 'Choose files');
  await click(w, 'Choose destination');
  expect(w.text()).toContain('needs more space');
  expect(w.get('button.primary').attributes('disabled')).toBeDefined();
  await w.setProps({ context: { ...context, visible: false } });
  await w.setProps({ context });
  expect(w.text()).toContain('needs more space');
  expect(mocks.call).toHaveBeenCalledTimes(3);
  w.unmount();
});

const samples = [
  { handle: 'one', name: 'original.mp4', bytes: 8500 },
  { handle: 'two', name: 'smaller.mp4', bytes: 6100 },
];
it('compares local video frames in sync and releases handles without keeping a file path', async () => {
  const frames = ['a', 'b', 'c', 'd', 'e'].map((c) => 'data:image/jpeg;base64,' + c);
  mocks.call.mockResolvedValueOnce(samples).mockResolvedValueOnce(frames).mockResolvedValueOnce(frames).mockResolvedValue(null);
  const w = mount(SpaceActions, { props: { context, mode: 'shrink' } });
  await click(w, 'Compare two previews');
  expect(w.text()).toContain('2.4 KB smaller');
  expect(mocks.call).toHaveBeenCalledWith('lookAtMedia', { handle: 'one', ask: { look: 'film', count: 5, start: 0, end: 0 } });
  expect(mocks.call).toHaveBeenLastCalledWith('forget', { handles: ['one', 'two'] });
  await w.get('input[type="range"]').setValue('3');
  expect(w.findAll('.still img').map((i) => i.attributes('src'))).toEqual([frames[3], frames[3]]);
  await w.setProps({ context: { ...context, visible: false } });
  await w.setProps({ context });
  // The sizes stay. The pictures do not, in case someone else looks next.
  expect(w.text()).toContain('2.4 KB smaller');
  expect(w.findAll('.still img')).toHaveLength(0);
  w.unmount();
});

it('rejects nonlocal video previews and releases handles when one file fails', async () => {
  mocks.call
    .mockResolvedValueOnce(samples)
    .mockResolvedValueOnce(Array(5).fill('https://invalid.example'))
    .mockRejectedValueOnce(new Error('unsupported'))
    .mockResolvedValue(null);
  const w = mount(SpaceActions, { props: { context, mode: 'shrink' } });
  await click(w, 'Compare two previews');
  expect(w.text()).toContain('Preview unavailable');
  expect(w.find('.still img').exists()).toBe(false);
  expect(mocks.call).toHaveBeenLastCalledWith('forget', { handles: ['one', 'two'] });
  w.unmount();
});

it('takes local picture snapshots, compares pixels and handles a PDF beside its copy', async () => {
  vi.stubGlobal('ImageData', class {});
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({
    putImageData: vi.fn(),
  } as unknown as CanvasRenderingContext2D);
  vi.spyOn(HTMLCanvasElement.prototype, 'toDataURL').mockReturnValue('data:image/png;base64,QQ==');
  mocks.draw.mockResolvedValue({ data: new Uint8ClampedArray(4), width: 1, height: 1, full: [50, 50] });
  const pair = (ext: string) => samples.map((file) => ({ ...file, name: file.name.replace('.mp4', ext) }));
  mocks.call
    .mockResolvedValueOnce(pair('.png'))
    .mockResolvedValueOnce({ identical: true })
    .mockResolvedValueOnce(null)
    .mockResolvedValueOnce(pair('.pdf'))
    .mockResolvedValue(null);
  const w = mount(SpaceActions, { props: { context, mode: 'shrink' } });
  await click(w, 'Compare two previews');
  expect(w.findAll('.still img')).toHaveLength(2);
  expect(w.text()).toContain('Every pixel is identical');
  expect(mocks.call).toHaveBeenCalledWith('comparePictures', { left: 'one', right: 'two' });
  await click(w, 'Compare two previews');
  expect(w.text()).toContain('First page');
  expect(w.text()).toContain('Compare PDF pages');
  expect(w.text()).not.toContain('Every pixel');
  expect(mocks.call).toHaveBeenLastCalledWith('forget', { handles: ['one', 'two'] });
  w.unmount();
});

it('offers a single reviewed return for a whole eligible batch with no preselection', async () => {
  mocks.call
    .mockResolvedValueOnce({ batches: [{ ...moved, items: [...moved.items, { ...photo, status: 'moved' }] }] })
    .mockResolvedValueOnce({ ...moved, items: [doc, photo].map((f) => ({ ...f, status: 'restored' })) });
  const w = mount(TidyDownloads, { props: { context, historyOnly: true } });
  await click(w, 'Review Downloads moves');
  await click(w, 'Review undo');
  expect(w.findAll('input:checked')).toHaveLength(0);
  await click(w, 'Review whole batch');
  expect(w.text()).toContain('Return 2 files');
  expect(mocks.call).toHaveBeenCalledOnce();
  await click(w, 'Return 2 files');
  expect(mocks.call).toHaveBeenLastCalledWith('careTidyUndo', { batch: 'saved', items: ['one', 'two'] });
  w.unmount();
});

it('offers to keep originals only after all copies have been checked', async () => {
  const copied = { id: 'done', state: 'completed', files: 2, done: 2, skipped: 0, failed: 0, leftOut: 0 };
  mocks.call
    .mockResolvedValueOnce(from)
    .mockResolvedValueOnce(to)
    .mockResolvedValueOnce(plan)
    .mockResolvedValueOnce(plan)
    .mockResolvedValueOnce('done')
    .mockResolvedValueOnce([copied])
    .mockResolvedValue([]);
  const w = mount(TidyTransfer, { props: { context } });
  await click(w, 'Choose files');
  await click(w, 'Choose destination');
  await click(w, 'Copy and verify');
  expect(w.text()).toContain('2 files compared and complete');
  await click(w, 'Keep originals');
  expect(mocks.call.mock.calls.filter(([name]) => name === 'startTransfer')).toHaveLength(1);
  expect(w.text()).toContain('Choose files');
  w.unmount();
});
