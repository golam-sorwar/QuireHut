import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import JsonStudio from '@/components/studio/JsonStudio.vue';
import { bytes, limit } from '@/lib/studio/document';
import {
  documentCounter,
  lineCounter,
  sectionLimit,
  type DocumentCounts,
  type LineChunk,
  type LineCounts,
} from '@/lib/studio/lines';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));

const file = { name: 'events.NDJSON', bytes: limit + 1, handle: 'opaque' };
const first = { text: 'true\n!\n', encoding: 'utf-8', next: 7, total: file.bytes };
const panel = '[aria-label="JSON Lines inspection"]';
const open = 'button[aria-label="Open"]';
class Processor {
  terminate = vi.fn();
  constructor(readonly count: (chunk: LineChunk) => LineCounts | DocumentCounts = lineCounter()) {}
  onmessage?: (event: { data: LineCounts | DocumentCounts }) => void;
  postMessage = vi.fn((chunk: LineChunk) => this.onmessage?.({ data: structuredClone(this.count(chunk)) }));
}
function render(worker = new Processor()) {
  vi.stubGlobal(
    'Worker',
    vi.fn(function () {
      return worker;
    }),
  );
  return mount(JsonStudio, { props: { initial: 'structured' } });
}
afterEach(() => {
  call.mockReset();
  vi.unstubAllGlobals();
});

it('opens oversized JSON Lines in sections without replacing the current input', async () => {
  const worker = new Processor();
  const w = render(worker);
  const input = w.get('#u01-input');
  await input.setValue('{"keep":1}');
  let reply!: (data: typeof first) => void;
  call
    .mockResolvedValueOnce([file])
    .mockResolvedValueOnce(first)
    .mockReturnValueOnce(
      new Promise((resolve) => {
        reply = resolve;
      }),
    );
  await w.get(open).trigger('click');
  await flushPromises();
  expect(call).toHaveBeenCalledWith('pickFiles', expect.objectContaining({ only: expect.arrayContaining(['jsonl', 'ndjson']) }));
  expect(call).toHaveBeenCalledWith('runTool', {
    kind: 'devtools.logPage',
    params: { offset: 0, encoding: 'utf-8', raw: true, task: expect.any(String) },
    handles: [file.handle],
  });
  expect(call).toHaveBeenLastCalledWith(
    'runTool',
    expect.objectContaining({ params: expect.objectContaining({ offset: 7, raw: true }) }),
  );
  expect(w.get(panel).text()).toContain('2 lines checked · 1 accepted · 1 rejected');
  expect(w.get(panel).text()).toContain('Rejected lines: 2');
  await w.get(`${panel} button`).trigger('click');
  expect(worker.terminate).toHaveBeenCalledOnce();
  reply({ ...first, next: 14 });
  await flushPromises();
  expect(worker.postMessage).toHaveBeenCalledOnce();
  // The read that was under way is given up as well.
  expect(call).toHaveBeenCalledTimes(4);
  const { task } = call.mock.calls[2]![1].params;
  expect(call).toHaveBeenLastCalledWith('runTool', { kind: 'devtools.cancel', params: { task }, handles: [] });
  expect(w.get(panel).text()).toContain('Cancelled. Counts are partial.');
  expect((input.element as HTMLTextAreaElement).value).toBe('{"keep":1}');
  w.unmount();
});

it('checks every row across a large UTF-8 stream and shows only the first 50 rejected line numbers', async () => {
  const worker = new Processor();
  const w = render(worker);
  const row = '{"id":9007199254740993,"price":1e400,"price":-0,"title":"🌳"}\r\n';
  const section = row.repeat(1999) + 'not JSON\n';
  const size = bytes(section);
  const total = 3 + size * 51 + 4;
  call.mockResolvedValueOnce([{ ...file, name: 'large.jsonl', bytes: total }]);
  for (let i = 1; i <= 51; i++) call.mockResolvedValueOnce({ text: section, next: 3 + i * size, total });
  call.mockResolvedValueOnce({ text: 'null', next: total, total });
  await w.get(open).trigger('click');
  await flushPromises();
  expect(call).toHaveBeenCalledTimes(53);
  expect(worker.postMessage).toHaveBeenLastCalledWith({ section: 'null', last: true, whole: false });
  expect(worker.terminate).toHaveBeenCalledOnce();
  const report = w.get(panel).text();
  expect(report).toContain('Inspection complete.');
  expect(report).toContain(`${(102001).toLocaleString()} lines checked · ${(101950).toLocaleString()} accepted · 51 rejected`);
  expect(report).toContain('Rejected lines (first 50): 2000, 4000');
  expect(report).toContain('98000, 100000');
  expect(report).not.toContain('102000');
  expect(report).not.toContain('price');
  expect(w.emitted('dirty')).toBeUndefined();
  w.unmount();
});

it('counts blank and too-deep lines, handles a split CRLF and stops an unbounded unfinished line', () => {
  const count = lineCounter();
  expect(count({ section: '\nfalse\r', last: false })).toMatchObject({ lines: 1, rejected: 1 });
  const deep = '['.repeat(257) + ']'.repeat(257);
  expect(count({ section: `\n${deep}\r\n[1,]\n`, last: true })).toEqual({
    lines: 4,
    rejected: 3,
    numbers: [1, 3, 4],
    tooLong: false,
  });
  const long = lineCounter();
  long({ section: 'é'.repeat(sectionLimit / 2 - 1) + '\r', last: false });
  expect(long({ section: '{}\n', last: true }).tooLong).toBe(true);
});

it('waits for a section to finish and terminates active work on cancel or close, even if a result arrives late', async () => {
  for (const close of [false, true]) {
    const worker = new Processor();
    worker.postMessage.mockImplementationOnce(() => {});
    const w = render(worker);
    call.mockResolvedValueOnce([file]).mockResolvedValueOnce(first);
    await w.get(open).trigger('click');
    await flushPromises();
    expect(call).toHaveBeenCalledTimes(2);
    const late = worker.onmessage!;
    if (close) w.unmount();
    else await w.get(`${panel} button`).trigger('click');
    expect(worker.terminate).toHaveBeenCalledOnce();
    late({ data: { lines: 7, rejected: 0, numbers: [], tooLong: false } });
    await flushPromises();
    expect(call).toHaveBeenCalledTimes(2);
    if (!close) {
      expect(w.get(panel).text()).toContain('0 lines checked');
      w.unmount();
    }
    call.mockReset();
  }
});

it.each([
  [{ ...first, total: limit }, 'File changed'],
  [{ ...first, next: 0 }, 'Inspection stopped'],
  [{ code: 'inputChanged' }, 'File changed'],
  [{ code: 'invalidRequest', detail: '/private/path' }, 'UTF-8 without NUL'],
  [{ code: 'io', detail: '/private/path' }, 'Inspection stopped'],
] as const)('stops safely on a bad section or native read error: %o', async (reply, message) => {
  const worker = new Processor();
  const w = render(worker);
  call.mockResolvedValueOnce([file]);
  if ('code' in reply) call.mockRejectedValueOnce(reply);
  else call.mockResolvedValueOnce(reply);
  await w.get(open).trigger('click');
  await flushPromises();
  expect(w.get(panel).text()).toContain(message);
  expect(w.text()).not.toContain('/private/path');
  expect(worker.terminate).toHaveBeenCalledOnce();
  expect(worker.postMessage).not.toHaveBeenCalled();
  w.unmount();
});

it('does not fall back to reading into the editor if the worker is unavailable or an earlier open finishes late', async () => {
  const w = render();
  vi.stubGlobal('Worker', undefined);
  let reply!: (data: { text: string }) => void;
  call
    .mockResolvedValueOnce([{ ...file, name: 'early.json', bytes: 2 }])
    .mockReturnValueOnce(
      new Promise((resolve) => {
        reply = resolve;
      }),
    )
    .mockResolvedValueOnce([file]);
  await w.get(open).trigger('click');
  await w.get(open).trigger('click');
  await flushPromises();
  reply({ text: '{}' });
  await flushPromises();
  expect(call).toHaveBeenCalledTimes(3);
  expect(w.get(panel).text()).toContain('Could not start');
  expect((w.get('#u01-input').element as HTMLTextAreaElement).value).toBe('');
  w.unmount();
});

it('keeps the editable path at the exact size boundary', async () => {
  const w = render();
  call.mockResolvedValueOnce([{ ...file, bytes: limit }]).mockResolvedValueOnce({ text: 'true' });
  await w.get(open).trigger('click');
  await flushPromises();
  expect(call).toHaveBeenLastCalledWith('runTool', { kind: 'devtools.open', handles: [file.handle], params: {} });
  expect(w.find('[aria-label$=" inspection"]').exists()).toBe(false);
  w.unmount();
});

it('checks a large JSON file as one document and says where it breaks', async () => {
  const worker = new Processor(documentCounter());
  const w = render(worker);
  call.mockResolvedValueOnce([{ ...file, name: 'normal.json' }]);
  const text = '[{"id":1,"tags":["a"]},\n';
  call.mockResolvedValueOnce({ text, next: sectionLimit, total: file.bytes });
  call.mockResolvedValueOnce({ text: ' ', next: 2 * sectionLimit, total: file.bytes });
  call.mockResolvedValueOnce({ text: '{"id":2},]', next: file.bytes, total: file.bytes });
  await w.get(open).trigger('click');
  await flushPromises();
  expect(worker.postMessage).toHaveBeenCalledWith({ section: text, last: false, whole: true });
  const report = w.get('[aria-label="JSON inspection"]').text();
  expect(report).toContain('2 records · 2 objects · 2 lists');
  expect(report).toContain('Line 2, column 11: Trailing comma or missing value. The rest was not checked.');
  expect((w.get('#u01-input').element as HTMLTextAreaElement).value).toBe('');
  w.unmount();
});

it('reads the same document whatever the place where its sections end', () => {
  const text = '{"a":[1,-0.5e+3,true,null,"\\u00e9\\"q🌳"],\r\n"b":{},"c":[[]]}\n';
  const read = (cut: number) => {
    const count = documentCounter();
    if (cut) count({ section: text.slice(0, cut), last: false });
    return count({ section: text.slice(cut), last: true });
  };
  expect(read(0)).toEqual({ records: 1, values: 10, objects: 2, arrays: 3, depth: 3, line: 3, error: '' });
  for (let cut = 1; cut < text.length; cut++) expect(read(cut), String(cut)).toEqual(read(0));
  for (const bad of ['', '[1 2]', '{"a"}', '[1}', '01', 'tru', '"a\nb"', '[1]]', '['.repeat(257), '{,}', '["\\x"]'])
    expect(documentCounter()({ section: bad, last: true }).error, bad).not.toBe('');
});
