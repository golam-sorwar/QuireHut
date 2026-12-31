import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import { reactive } from 'vue';
import * as bridge from '@/lib/bridge';
import { activeId, openReviewedTable, tabs, unsaved, written } from '@/lib/store';
import { goBack, returns } from '@/lib/sendTo/route';
import { incoming } from '@/words/inbox';
import { fromInput } from '@/words/layout';
import { reportMarkdown } from '@/components/devtools/api/report';
import { blankProject, blankRequest } from '@/components/devtools/api/request';
import SendTo from '@/components/work/SendTo.vue';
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
it('checks dependencies locally in run order without displaying values, even before a missing input is fixed', async () => {
  const p = project();
  p.environments[0]!.variables = [
    { kind: 'plain', name: 'base', value: 'http://localhost/{{region}}' },
    { kind: 'plain', name: 'region', value: 'private-region' },
    { kind: 'secret', name: 'session' },
  ];
  p.requests[0]!.address = '{{base}}/{{book}}/{{unknown}}';
  p.requests.push(blankRequest(), { ...blankRequest(), address: '{{base}}/{{book}}', body: '{{session}}' });
  p.requests[1]!.checks = [{ kind: 'capture', field: 'response.id', value: 'book' }];
  const secrets = new Map([[p.environments[0]!.variables[2]!, 'private-key']]);
  const w = mount(FolderRun, { props: { ...props(p), secrets } });
  try {
    await press(w, 'Check dependencies');
    const dependencies = w.get('[aria-label="Request dependencies"]').text();
    expect(dependencies).toContain('region · environment');
    expect(dependencies).toContain('book · not available until request 2');
    expect(dependencies).toContain('unknown · missing');
    expect(dependencies).toContain('Gives: book');
    expect(dependencies).toContain('book · request 2');
    expect(dependencies).toContain('Secret · set');
    expect(dependencies).not.toMatch(/private-|response.id|session/);
    await press(w, 'Review run');
    expect(w.text()).toContain('A variable is missing');
    expect(sendApi).not.toHaveBeenCalled();
  } finally {
    w.unmount();
  }
});
it('groups attempts and sends only the reviewed Markdown to notes, Word and a saved file', async () => {
  const p = project();
  p.requests[0]!.name = 'private-title';
  p.requests[0]!.address = 'http://localhost/private-address';
  p.environments[0]!.name = 'private-environment';
  vi.mocked(sendApi)
    .mockResolvedValueOnce({ ...reply, elapsed: 30, body: '{"id":"private-value"}' })
    .mockResolvedValueOnce({ ...reply, elapsed: 40, status: 500 })
    .mockRejectedValueOnce(Error('private-error'));
  const call = vi.spyOn(bridge, 'call').mockResolvedValue({ grant: 'file' });
  const w = mount(FolderRun, { props: props(p) });
  try {
    await w.get('[aria-label="Repeat"]').setValue('3');
    await press(w, 'Review run');
    await press(w, 'Run');
    const groups = w.get('[aria-label="Result groups"]');
    expect(groups.text()).toContain('Request 1');
    expect(groups.text()).toContain('1 passed · 2 failed');
    await w.get('[aria-label="Group results by"]').setValue('status');
    expect(groups.text()).toContain('HTTP 500');
    expect(groups.text()).toContain('slowest 40 ms');
    expect(groups.text()).toContain('No HTTP status');
    expect(w.findComponent(SendTo).exists()).toBe(false);
    await press(w, 'Review report');
    const text = w.get('[aria-label="Report preview"]').element.textContent!;
    expect(text).toContain('# API run results');
    expect(text).toContain('HTTP 500');
    expect(text).toContain('No answer');
    expect(text).not.toContain('private-');
    const send = w.getComponent(SendTo);
    expect(send.props('text')!()).toBe(text);
    expect(send.props('markdown')!()).toBe(text);
    await press(w, 'Save Markdown');
    expect(call).toHaveBeenCalledWith('pickSave', { name: 'Results.md' });
    expect(call).toHaveBeenLastCalledWith('runTool', expect.objectContaining({ params: { tool: 'text', content: text } }));
    await w.get('[aria-label="Group results by"]').setValue('outcome');
    expect(w.findComponent(SendTo).exists()).toBe(false);
    expect(groups.text()).toContain('No answer');
    expect(sendApi).toHaveBeenCalledTimes(3);
  } finally {
    w.unmount();
  }
});
it('sends only reviewed attempts to Word and Markdown, keeping failed checks and uncertain writes without secrets', async () => {
  const p = project();
  p.name = 'private-project';
  p.environments[0]!.name = 'private-environment';
  p.requests[0] = {
    ...blankRequest(),
    name: 'private-request',
    method: 'POST',
    address: 'http://localhost/private-path',
    headers: [{ kind: 'secret', name: 'Authorization' }],
    body: 'private-body',
  };
  p.requests[0]!.checks = [{ kind: 'equals', field: 'id', value: 'private-expected' }];
  const secrets = new Map([[p.requests[0]!.headers[0]!, 'Bearer private-credential']]);
  vi.mocked(sendApi)
    .mockResolvedValueOnce({ ...reply, status: 202, body: '{"id":"private-expected"}' })
    .mockResolvedValueOnce({ ...reply, status: 201, body: '{"id":"private-answer"}' })
    .mockRejectedValueOnce(Error('private-timeout'));
  const call = vi.spyOn(bridge, 'call');
  const w = mount(FolderRun, { props: { ...props(p), secrets }, global: { stubs: { teleport: true } } });
  try {
    await w.get('[aria-label="Repeat"]').setValue('3');
    await press(w, 'Review run');
    await press(w, 'Run');
    expect(vi.mocked(sendApi).mock.calls[0]![0].headers[0]).toMatchObject({ value: 'Bearer private-credential' });
    await press(w, 'Review report');
    expect(w.get('[aria-label="Report preview"]').text()).toContain('1 passed · 2 failed');
    await w.get('[aria-label="Include attempt 1 in report"]').setValue(false);
    expect(w.find('[aria-label="Report preview"]').exists()).toBe(false);
    expect(w.get('[aria-label="Include attempt 3 in report"]').attributes('disabled')).toBeDefined();
    await press(w, 'Review report');
    const text = w.get('[aria-label="Report preview"]').element.textContent!;
    expect(text).toContain('Selected: 2 of 3');
    expect(text).toContain('0 passed · 2 failed');
    expect(text).toContain('Row 2 · Request 1 · Failed · Answered · HTTP 201');
    expect(text).toContain('Row 3 · Request 1 · Failed · May have been applied · No HTTP status');
    expect(text).not.toMatch(/private-|localhost|HTTP 202|Row 1 ·/);
    await press(w, 'Send to');
    await press(w, 'Document Studio');
    const word = incoming.get(activeId.value)!;
    expect(word).toEqual({ name: 'API run results', markdown: text });
    expect(fromInput(word).map((block) => block.text)).toContain('• Row 2 · Request 1 · Failed · Answered · HTTP 201 · 20 ms');
    goBack();
    await flushPromises();
    call.mockRejectedValueOnce(Error('private-error'));
    await press(w, 'Open in Markdown Studio');
    expect(w.get('[role="status"]').text()).toContain('Could not open the report');
    expect(w.text()).not.toContain('private-error');
    expect(activeId.value).toBe('home');
    call.mockResolvedValueOnce({ session: 'draft', name: 'Results.md', text, saved: false });
    await press(w, 'Open in Markdown Studio');
    expect(call).toHaveBeenCalledWith('markdown', { ask: { act: 'new', name: 'Results.md', text, received: true } });
    expect(written.get(activeId.value)?.text).toBe(text);
    expect(unsaved.get(activeId.value)?.()).toBe(true);
    goBack();
    expect(activeId.value).toBe('home');
    expect(sendApi).toHaveBeenCalledTimes(3);
  } finally {
    w.unmount();
    activeId.value = 'home';
    tabs.splice(1);
    incoming.clear();
    returns.clear();
    written.clear();
    unsaved.clear();
  }
});
it('closes an unclaimed Markdown draft if the run changes before the editor opens', async () => {
  const p = project();
  const w = mount(FolderRun, { props: props(p) });
  vi.mocked(sendApi).mockResolvedValue(reply);
  let finish!: () => void;
  const wait = new Promise<void>((resolve) => (finish = resolve));
  const call = vi
    .spyOn(bridge, 'call')
    .mockImplementationOnce(async () => {
      await wait;
      return { session: 'stale' };
    })
    .mockResolvedValue(undefined);
  try {
    await press(w, 'Review run');
    await press(w, 'Run');
    await w.get('[aria-label="Include all attempts in report"]').setValue(false);
    expect(
      w
        .findAll('button')
        .find((b) => b.text() === 'Review report')!
        .attributes('disabled'),
    ).toBeDefined();
    await w.get('[aria-label="Include all attempts in report"]').setValue(true);
    await press(w, 'Review report');
    await press(w, 'Open in Markdown Studio');
    p.requests[0]!.name = 'Changed';
    await flushPromises();
    finish();
    await flushPromises();
    expect(call).toHaveBeenLastCalledWith('markdown', { ask: { act: 'close', session: 'stale' } });
    expect(written.size).toBe(0);
    expect(activeId.value).toBe('home');
    expect(sendApi).toHaveBeenCalledTimes(1);
  } finally {
    finish();
    w.unmount();
  }
});
it('keeps a late uncertain write in a bounded report instead of showing only successful attempts', () => {
  const passed = { row: 0, index: 0, ok: true, status: 200, elapsed: 1, problem: '' };
  const report = reportMarkdown(
    [
      ...Array.from({ length: 1000 }, (_, row) => ({ ...passed, row })),
      { ...passed, row: 1000, ok: false, status: 0, outcome: 'uncertain', problem: 'private-message' },
    ],
    'request',
    0,
  );
  expect(report).toContain('Row 1001 · Request 1 · Failed · May have been applied · No HTTP status');
  expect(report.match(/- Row /g)).toHaveLength(1000);
  expect(report).not.toContain('private-message');
});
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
    expect(p.requests[0]!.checks).toEqual([
      { kind: 'capture', field: 'data.id', value: 'student' },
      { kind: 'kind', field: 'items', value: 'array' },
    ]);
    await press(w, 'Remove step 1');
    expect(p.requests[0]!.checks).toHaveLength(1);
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
  p.requests[0]!.checks = [{ kind: 'capture', field: 'id', value: 'id' }];
  p.requests[1]!.checks = [{ kind: 'status', field: '', value: '201' }];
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
it('uses only chosen physical sheet rows, in order, and refuses missing or ambiguous rows', async () => {
  const p = project();
  p.requests[0]!.address = 'http://localhost/{{id}}';
  const file = { name: 'books.csv', handle: 'books', revision: 'one', info: null, error: null, bytes: 15 };
  const rows = [2, 5, 8].map((sourceRow) => ({ sourceRow, cells: ['item' + sourceRow] }));
  vi.spyOn(bridge, 'call').mockResolvedValue({ headers: ['id'], rows });
  vi.mocked(sendApi).mockResolvedValue(reply);
  const w = mount(FolderRun, { props: { ...props(p), input: { file, sourceRows: [8, 2] } } });
  try {
    await press(w, 'Review run');
    expect(w.text()).toContain('2 chosen rows');
    await press(w, 'Run');
    expect(vi.mocked(sendApi).mock.calls.map(([r]) => r.address)).toEqual(['http://localhost/item8', 'http://localhost/item2']);
    expect(w.findAll('tbody tr td:first-child').map((cell) => cell.text())).toEqual(['8', '2']);
    await press(w, 'Open as table');
    expect(vi.mocked(openReviewedTable).mock.calls[0]![0].rows.map((row) => row.cells[0])).toEqual(['8', '2']);
    await w.setProps({ input: { file, sourceRows: [5] } });
    await press(w, 'Check dependencies');
    await press(w, 'Review run');
    expect(w.text()).toContain('1 chosen row ·');
    expect(w.text()).toContain('1 request · Local');
    expect(w.get('[aria-label="Request dependencies"]').text()).toContain('id · table column');
    for (const sourceRows of [[], [2, 3], [5, 5], [8]]) {
      if (sourceRows.length === 1) rows.push(rows[2]!);
      await w.setProps({ input: { file, sourceRows } });
      await press(w, 'Review run');
      expect(w.text()).toContain('Could not match the saved rows');
      expect(w.findAll('button').some((b) => b.text() === 'Run')).toBe(false);
      expect(sendApi).toHaveBeenCalledTimes(2);
    }
  } finally {
    w.unmount();
  }
});
it('reports both interrupted writes and runs only the rest unless a specific replay is approved', async () => {
  const p = project();
  p.requests[0]!.method = 'POST';
  let finish!: () => void;
  const wait = new Promise<void>((resolve) => (finish = resolve));
  vi.mocked(sendApi).mockImplementation(async () => {
    await wait;
    throw Error('synthetic-private');
  });
  const files: string[] = [];
  vi.spyOn(bridge, 'call').mockImplementation((async (name: string, args: any) => {
    if (name === 'pickSave') return { grant: 'file' };
    files.push(args.params.content);
  }) as typeof bridge.call);
  const w = mount(FolderRun, { props: props(p) });
  try {
    await w.get('[aria-label="Repeat"]').setValue('3');
    await w.get('[aria-label="Rows at once"]').setValue('2');
    await press(w, 'Review run');
    await press(w, 'Run');
    await press(w, 'Cancel run');
    finish();
    await flushPromises();
    expect(w.findAll('tbody tr')).toHaveLength(2);
    expect(sendApi).toHaveBeenCalledTimes(2);
    for (const label of ['Save table', 'Save HTML', 'Save JUnit']) await press(w, label);
    expect(files).toHaveLength(3);
    for (const file of files) {
      expect(file).not.toContain('synthetic-private');
      expect(file.match(/May have been applied/g)).toHaveLength(2);
    }
    await press(w, 'Review report');
    const preview = w.get('[aria-label="Report preview"]').text();
    expect(preview).toContain('Attempts: 2 · Not started: 1');
    expect(preview.match(/May have been applied/g)).toHaveLength(2);
    expect(preview).not.toContain('synthetic-private');
    await w.get('[aria-label="Rows at once"]').setValue('1');
    await w
      .findAll('label')
      .find((label) => label.text().includes('Stop at the first failure'))!
      .get('input')
      .setValue(true);
    expect(w.findAll('tbody tr')).toHaveLength(2);
    expect(w.text()).not.toContain('Review run');
    vi.mocked(sendApi).mockResolvedValue(reply);
    await press(w, 'Review remaining');
    expect(sendApi).toHaveBeenCalledTimes(2);
    await press(w, 'Run');
    expect(sendApi).toHaveBeenCalledTimes(3);
    expect(w.find('[aria-label="Report preview"]').exists()).toBe(false);
    expect(w.findAll('tbody tr')).toHaveLength(3);
    await press(w, 'Review remaining');
    await w.get('[aria-label="Replay row 2 request 1"]').setValue(true);
    await press(w, 'Run');
    expect(sendApi).toHaveBeenCalledTimes(4);
    expect(w.findAll('tbody tr')).toHaveLength(4);
    await w.get('[aria-label="Include all attempts in report"]').setValue(false);
    await press(w, 'Review report');
    const selected = w.get('[aria-label="Report preview"]').text();
    expect(selected).toContain('Selected: 2 of 4');
    expect(selected).toContain('Attempts: 4 · Not started: 0');
    expect(selected.match(/May have been applied/g)).toHaveLength(2);
    expect(selected).not.toContain('HTTP 200');
  } finally {
    finish();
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
it('keeps the observed write status if reading the rest of the body fails', async () => {
  const p = project();
  p.requests[0]!.method = 'POST';
  p.requests[0]!.checks = [{ kind: 'equals', field: 'id', value: '2' }];
  vi.mocked(sendApi).mockResolvedValue({ ...reply, id: 'answer', status: 201, more: true, body: '{', next: 1 });
  vi.spyOn(bridge, 'call').mockRejectedValue(Error('synthetic-private'));
  const w = mount(FolderRun, { props: props(p) });
  try {
    await press(w, 'Review run');
    await press(w, 'Run');
    const result = w.get('tbody tr').text();
    expect(result).toContain('201');
    expect(result).toContain('Answered · incomplete body');
    expect(result).not.toMatch(/May have been applied|synthetic-private/);
    await press(w, 'Review report');
    expect(w.get('[aria-label="Report preview"]').text()).toContain('Failed · Answered · incomplete body · HTTP 201');
    expect(sendApi).toHaveBeenCalledTimes(1);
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
