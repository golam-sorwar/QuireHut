import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import { reactive } from 'vue';
import * as bridge from '@/lib/bridge';
import { openReviewedTable } from '@/lib/store';
import { blankProject, blankRequest } from '@/components/devtools/api/request';
import FolderRun from '@/components/devtools/api/FolderRun.vue';
import CheckEditor from '@/components/devtools/api/CheckEditor.vue';
import { sendApi, cancelApi } from '@/components/devtools/api/dispatch';

vi.mock('@/components/devtools/api/dispatch', () => ({ sendApi: vi.fn(), cancelApi: vi.fn(async () => {}) }));
vi.mock('@/lib/store', async (real) => ({ ...(await real<typeof import('@/lib/store')>()), openReviewedTable: vi.fn() }));
afterEach(() => {
  vi.restoreAllMocks();
  vi.clearAllMocks();
});
const reply = { status: 200, elapsed: 20, bytes: 8, body: '{"id":2}', headers: [] };
async function press(w: VueWrapper, label: string) {
  const b = w.findAll('button').find((b) => b.text().trim() === label || b.attributes('aria-label') === label);
  expect(b, label).toBeDefined();
  await b!.trigger('click');
  await flushPromises();
}
const project = () => reactive(blankProject());
const props = (p = project()) => ({ project: p, selected: 0, environment: 0, secrets: new Map() });
it('keeps captures separately from editable checks, focuses additions and never saves returned values', async () => {
  const p = project(),
    w = mount(CheckEditor, { attachTo: document.body, props: { project: p, index: 0, capture: true } });
  try {
    await press(w, 'Use this value later');
    const field = w.get('[aria-label="Response field 1"]');
    expect(document.activeElement).toBe(field.element);
    await field.setValue('data.id');
    await w.get('[aria-label="Keep as 1"]').setValue('student');
    expect(w.text()).toContain('for the next requests');
    await w.setProps({ capture: false });
    await press(w, 'Add check');
    await w.get('[aria-label="Check 1"]').setValue('kind');
    await w.get('[aria-label="Check field 1"]').setValue('items');
    await w.get('[aria-label="Check value 1"]').setValue('array');
    expect(p.checks?.[0]).toEqual([
      { kind: 'capture', field: 'data.id', value: 'student' },
      { kind: 'kind', field: 'items', value: 'array' },
    ]);
    await press(w, 'Remove step 1');
    expect(p.checks?.[0]).toHaveLength(1);
  } finally {
    w.unmount();
  }
});
it('reviews CSV targets without sending, confirms protected changes, opens failures and sends the report to a sheet', async () => {
  const p = project();
  p.environments[0]!.protected = true;
  p.folders = [['Books'], ['Books', 'Orders'], ['Other']];
  p.requests = [
    { ...blankRequest(), name: 'Create', method: 'POST', address: 'http://localhost:{{port}}/records' },
    { ...blankRequest(), name: 'Detail', address: 'http://localhost:8084/{{id}}' },
    blankRequest(),
  ];
  p.checks = [[{ kind: 'capture', field: 'id', value: 'id' }], [{ kind: 'status', field: '', value: '201' }]];
  const calls: string[] = [];
  vi.spyOn(bridge, 'call').mockImplementation((async (name: string, args: any) => {
    calls.push(name);
    if (name === 'pickFiles') return [{ name: 'rows.csv', handle: 'csv' }];
    expect(args.kind).toBe('data.import');
    expect(args.handles).toEqual(['csv']);
    return { headers: ['port'], rows: [{ cells: ['8082'] }, { cells: ['8083'] }] };
  }) as typeof bridge.call);
  vi.mocked(sendApi).mockResolvedValue(reply);
  const w = mount(FolderRun, { props: { ...props(p), environmentId: 'test-env' } });
  try {
    await w.get('[aria-label="Run once per row"]').setValue('csv');
    await press(w, 'Review run');
    expect(calls).toEqual(['pickFiles', 'runTool']);
    expect(sendApi).not.toHaveBeenCalled();
    for (const port of ['8082', '8083', '8084']) expect(w.text()).toContain('localhost:' + port);
    expect(w.text()).toContain('POST');
    expect(
      w
        .findAll('button')
        .find((b) => b.text() === 'Run')
        ?.attributes('disabled'),
    ).toBeDefined();
    await w.get('[aria-label="Confirm protected changes"]').setValue(true);
    await press(w, 'Run');
    const sent = vi.mocked(sendApi).mock.calls;
    expect(sent.map((args) => args[0].address)).toEqual([
      'http://localhost:8082/records',
      'http://localhost:8084/2',
      'http://localhost:8083/records',
      'http://localhost:8084/2',
    ]);
    expect(new Set(sent.map((args) => args[2])).size).toBe(4);
    expect(new Set(sent.map((args) => args[4]?.runId)).size).toBe(1);
    expect(sent[0]![3]).toBe('test-env');
    expect(sent[0]![4]).toMatchObject({
      run: true,
      protected: true,
      hosts: ['http://localhost:8082', 'http://localhost:8083', 'http://localhost:8084'],
      runId: expect.any(String),
    });
    expect(w.text()).toContain('2 passed');
    expect(w.text()).toContain('2 failed');
    await press(w, 'Open as table');
    expect(openReviewedTable).toHaveBeenCalledWith(expect.objectContaining({ rows: expect.any(Array) }), undefined, true);
    const detail = w.findAll('tbody button').find((b) => b.text().includes('Detail'))!;
    await detail.trigger('click');
    expect(w.emitted('open')?.[0]).toEqual([1, reply]);
  } finally {
    w.unmount();
  }
});
it('executes all sample rows for each repeat and exports only inert summaries', async () => {
  const p = project();
  p.samples.tables = [{ name: 'Books', rows: 2, fields: [] }];
  p.requests[0]!.address = 'http://localhost/{{book}}';
  const files: string[] = [];
  vi.spyOn(bridge, 'call').mockImplementation((async (name: string, args: any) => {
    if (args.kind === 'api.sample') return { tables: [{ name: 'Books', rows: [{ book: 'A-private' }, { book: 'B-private' }] }] };
    if (name === 'pickSave') return { grant: 'file' };
    if (args.kind === 'devtools.save') {
      expect(args.saveGrant).toBe('file');
      files.push(args.params.content);
      return {};
    }
    throw Error('Unexpected request');
  }) as typeof bridge.call);
  vi.mocked(sendApi).mockResolvedValue(reply);
  const w = mount(FolderRun, { props: props(p) });
  try {
    await w.get('[aria-label="Run once per row"]').setValue('sample:0');
    await w.get('[aria-label="Repeat"]').setValue('2');
    await press(w, 'Review run');
    await press(w, 'Run');
    expect(sendApi).toHaveBeenCalledTimes(4);
    for (const button of ['Save table', 'Save HTML', 'Save JUnit']) await press(w, button);
    expect(files).toHaveLength(3);
    expect(files.join('')).not.toContain('private');
  } finally {
    w.unmount();
  }
});
it('cancels every in-flight operation and starts no more work', async () => {
  let finish!: () => void;
  const wait = new Promise<void>((resolve) => {
    finish = resolve;
  });
  vi.mocked(sendApi).mockImplementation(async () => {
    await wait;
    return reply;
  });
  const w = mount(FolderRun, { props: props() });
  try {
    await w.get('[aria-label="Repeat"]').setValue('5');
    await w.get('[aria-label="Rows at once"]').setValue('2');
    await press(w, 'Review run');
    await press(w, 'Run');
    expect(sendApi).toHaveBeenCalledTimes(2);
    await press(w, 'Cancel run');
    expect(cancelApi).toHaveBeenCalledTimes(2);
    finish();
    await flushPromises();
    expect(sendApi).toHaveBeenCalledTimes(2);
    expect(w.text()).toContain('Cancelled');
  } finally {
    finish();
    w.unmount();
  }
});
it('displays the unencrypted origin with no URL path and invalidates confirmation if the project changes', async () => {
  const p = project();
  p.requests[0]!.address = 'http://example.test/hidden';
  const w = mount(FolderRun, { props: props(p) });
  try {
    await press(w, 'Review run');
    expect(w.text()).toContain('Not encrypted');
    expect(w.text()).toContain('http://example.test');
    expect(w.text()).not.toContain('hidden');
    p.requests[0]!.address = 'http://localhost:9000/';
    await flushPromises();
    expect(w.text()).not.toContain('example.test');
    expect(w.findAll('button').find((b) => b.text() === 'Run')).toBeUndefined();
    expect(sendApi).not.toHaveBeenCalled();
  } finally {
    w.unmount();
  }
});
it('does not silently report successful work for cancelled rows', async () => {
  const p = project();
  vi.mocked(sendApi).mockResolvedValue({ ...reply, status: 404 });
  const w = mount(FolderRun, { props: props(p) });
  try {
    await w.get('[aria-label="Repeat"]').setValue('5');
    await w.get('input[type="checkbox"]').setValue(true);
    await press(w, 'Review run');
    await press(w, 'Run');
    expect(sendApi).toHaveBeenCalledTimes(1);
    expect(w.text()).toContain('1 failed');
    expect(w.text()).toContain('Stopped at the first failure');
  } finally {
    w.unmount();
  }
});

it('opens only complete, bounded ordinary JSON answers as a separate sheet in row order', async () => {
  const p = project();
  const w = mount(FolderRun, { props: props(p) });
  try {
    vi.mocked(sendApi)
      .mockResolvedValueOnce({ ...reply, body: '{"id":9007199254740993}' })
      .mockResolvedValueOnce({ ...reply, body: '{"id":4}' });
    await w.get('[aria-label="Repeat"]').setValue('2');
    await press(w, 'Review run');
    await press(w, 'Run');
    await press(w, 'Open answers as table');
    const [sheet] = vi.mocked(openReviewedTable).mock.calls[0]!;
    expect(sheet.rows.map((r) => r.cells[0])).toEqual(['9007199254740993', '4']);
    for (const data of [
      { body: '{"password":"synthetic"}' },
      { body: '{"test":{"token":"123"}}' },
      { binary: true },
      { more: true },
      { body: '{"name":"Bearer synthetic"}' },
      { body: '{"id":1,"id":2}' },
    ]) {
      vi.mocked(sendApi).mockResolvedValue({ ...reply, ...data });
      await press(w, 'Review run');
      await press(w, 'Run');
      expect(w.text()).not.toContain('Open answers as table');
    }
  } finally {
    w.unmount();
  }
});
