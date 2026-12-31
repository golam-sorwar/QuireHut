import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import FolderRun from '@/components/devtools/api/FolderRun.vue';
import { sendApi } from '@/components/devtools/api/dispatch';
import { blankProject, blankRequest, prepare } from '@/components/devtools/api/request';
import { dependencies, reviewRun, runRows, type StepCondition } from '@/components/devtools/api/runner';

vi.mock('@/components/devtools/api/dispatch', () => ({ sendApi: vi.fn(), cancelApi: vi.fn() }));
const reply = { status: 200, elapsed: 2, bytes: 2, body: '{}', headers: [] };
afterEach(() => {
  vi.restoreAllMocks();
  vi.resetAllMocks();
});

async function press(w: VueWrapper, label: string) {
  await w
    .findAll('button')
    .find((b) => b.text() === label)!
    .trigger('click');
  await flushPromises();
}

it('checks only active inputs, hides missing sign-in slots and flags circular and same-step dependencies', () => {
  const p = blankProject();
  p.groups = [{ path: [], signIn: { kind: 'bearer', slot: 'private-slot' } }];
  p.requests[0]!.headers = [{ kind: 'plain', name: 'Authorization', value: 'Bearer {{overridden}}' }];
  p.requests[0]!.fields = [{ kind: 'secret', name: 'unused' }];
  p.requests[0]!.address += '{{a}}/{{item}}/{{private-marker}}';
  p.environments[0]!.variables = [
    { kind: 'plain', name: 'a', value: '{{b}}' },
    { kind: 'plain', name: 'b', value: '{{a}}' },
    { kind: 'secret', name: 'private-name' },
  ];
  p.requests[0]!.checks = [{ kind: 'capture', field: 'private-field', value: 'item' }];
  const secrets = new Map([[p.environments[0]!.variables[2]!, 'private-marker']]);
  const steps = dependencies(p, 0, [0], secrets, []);
  expect(JSON.stringify(steps)).not.toMatch(/private-|overridden|Secret field/);
  expect(steps[0]!.needs).toContain('Sign-in secret · missing');
  expect(steps[0]!.needs).toContain('item · missing before this request');
  expect(steps[0]!.needs.join()).toContain('circular reference');
  expect(steps[0]!.gives).toEqual(['item']);
});

it('never promises a capture with an unusable name or one that would replace a secret', () => {
  const p = blankProject();
  p.environments[0]!.variables.push({ kind: 'secret', name: 'private-slot' });
  p.requests.push({ ...blankRequest(), address: 'http://localhost/{{wrong name}}' });
  p.requests[0]!.checks = ['wrong name', 'private-slot'].map((value) => ({ kind: 'capture', field: 'private-field', value }));
  const steps = dependencies(p, 0, [0, 1], new Map(), []);
  expect(steps[0]!.gives).toEqual(['Check capture 1', 'Check capture 2']);
  expect(steps[1]!.needs).toEqual(['Hidden name · missing']);
  expect(JSON.stringify(steps)).not.toContain('private-');
});

it('generates only on opt-in, once per parallel row and repeat, without changing ordinary sends or the project', async () => {
  const p = blankProject();
  p.environments[0]!.variables.push({ kind: 'plain', name: 'trace', value: '{{chain.uuid}}' });
  p.requests[0]!.address += '{{trace}}';
  p.requests[0]!.query = [{ kind: 'plain', name: 'when', value: '{{chain.timestamp}}' }];
  p.requests.push({ ...blankRequest(), method: 'POST', body: '{{chain.uuid}}:{{chain.timestamp}}:{{trace}}' });
  const original = JSON.stringify(p);
  let now = 1800000000000;
  vi.spyOn(Date, 'now').mockImplementation(() => now);
  vi.mocked(sendApi).mockImplementation(async () => {
    now += 1000;
    return reply;
  });
  const w = mount(FolderRun, { props: { project: p, selected: 0, environment: 0, secrets: new Map() } });
  try {
    expect(w.text()).not.toContain('chain.uuid');
    await press(w, 'Review run');
    expect(w.text()).toContain('A variable is missing');
    await w.get('[aria-label="Repeat"]').setValue('3');
    await w.get('[aria-label="Rows at once"]').setValue('2');
    await w.get('[aria-label="Fresh values per row"]').setValue(true);
    expect(w.text()).toMatch(/\{\{\s*chain\.uuid\s*\}\}/);
    await press(w, 'Check dependencies');
    await press(w, 'Review run');
    const panel = w.get('[aria-label="Request dependencies"]');
    expect(panel.text()).toContain('chain.uuid · generated per row');
    expect(panel.text()).toContain('chain.timestamp · generated per row');
    expect(sendApi).not.toHaveBeenCalled();
    await press(w, 'Run');
    const requests = vi.mocked(sendApi).mock.calls.map(([request]) => request);
    const first = requests.filter((request) => request.method === 'GET');
    const second = requests.filter((request) => request.method === 'POST');
    expect(first).toHaveLength(3);
    expect(second).toHaveLength(3);
    expect(new Set(first.map((request) => request.address)).size).toBe(3);
    expect(new Set(first.map((request) => JSON.stringify(request.query))).size).toBe(3);
    for (const request of first) {
      const uuid = new URL(request.address).pathname.slice(1);
      const when = request.query[0]!;
      expect(uuid).toMatch(/^[\da-f-]{36}$/);
      expect(when).toMatchObject({ value: expect.stringMatching(/^\d{10}$/) });
      expect(second.map((r) => r.body)).toContain(`${uuid}:${when.kind === 'plain' && when.value}:${uuid}`);
      expect(w.text()).not.toContain(uuid);
    }
    expect(JSON.stringify(p)).toBe(original);
    expect(prepare(p.requests[0]!, p.environments[0]!, new Map()).missing).toContain('chain.uuid');
  } finally {
    w.unmount();
  }
});

it('shows that a skipped producer cannot supply the remaining request, even when the environment has a stale value', async () => {
  const p = blankProject();
  p.folders = [['Other'], ['Books'], ['Books']];
  p.requests.push({ ...blankRequest(), method: 'POST' }, { ...blankRequest(), address: 'http://localhost/{{book}}' });
  p.environments[0]!.variables.push({ kind: 'plain', name: 'book', value: 'private-stale' });
  p.requests[1]!.checks = [{ kind: 'capture', field: 'id', value: 'book' }];
  vi.mocked(sendApi).mockRejectedValueOnce(Error());
  const w = mount(FolderRun, { props: { project: p, selected: 1, environment: 0, secrets: new Map() } });
  try {
    await w.get('input[type="checkbox"]').setValue(true);
    await press(w, 'Review run');
    await press(w, 'Run');
    await press(w, 'Review remaining');
    await press(w, 'Check dependencies');
    const panel = w.get('[aria-label="Request dependencies"]');
    expect(panel.text()).toContain('book · missing because request 2 is skipped');
    expect(panel.text()).not.toContain('private-');
    expect(panel.text()).not.toContain('Gives: book');
    await w.get('[aria-label="Replay row 1 request 2"]').setValue(true);
    expect(panel.text()).toContain('book · request 2');
    expect(panel.text()).toContain('Gives: book');
    expect(sendApi).toHaveBeenCalledTimes(1);
  } finally {
    w.unmount();
  }
});

it('retains the row ID on a reviewed replay but never reuses it in a new run', async () => {
  const p = blankProject();
  p.requests[0]!.method = 'POST';
  p.requests[0]!.body = '{{chain.uuid}}';
  vi.mocked(sendApi).mockRejectedValueOnce(Error()).mockResolvedValue(reply);
  const w = mount(FolderRun, { props: { project: p, selected: 0, environment: 0, secrets: new Map() } });
  try {
    await w.get('[aria-label="Fresh values per row"]').setValue(true);
    await press(w, 'Review run');
    await press(w, 'Run');
    await press(w, 'Review remaining');
    expect(sendApi).toHaveBeenCalledTimes(1);
    await w.get('[aria-label="Replay row 1 request 1"]').setValue(true);
    await press(w, 'Run');
    await press(w, 'Review run');
    await press(w, 'Run');
    const bodies = vi.mocked(sendApi).mock.calls.map(([r]) => r.body);
    expect(bodies).toHaveLength(3);
    expect(bodies[1]).toBe(bodies[0]);
    expect(bodies[2]).not.toBe(bodies[0]);
  } finally {
    w.unmount();
  }
});

it('refuses generated servers and collisions with environment values, columns or captures', () => {
  const p = blankProject();
  const review = (row = {}) => reviewRun(p, 0, [0], [row], new Map(), true);
  p.environments[0]!.variables.push({ kind: 'plain', name: 'host', value: '{{chain.uuid}}.localhost' });
  p.requests[0]!.address = 'http://{{host}}/';
  expect(() => review()).toThrow(/server address/);
  p.requests[0] = blankRequest();
  expect(() => review({ 'chain.timestamp': 'input' })).toThrow(/different name/);
  p.requests[0]!.checks = [{ kind: 'capture', field: 'id', value: 'chain.uuid' }];
  expect(() => review()).toThrow(/different name/);
  p.requests[0]!.checks = [];
  p.environments[0]!.variables.push({ kind: 'plain', name: 'chain.uuid', value: 'existing' });
  expect(() => review()).toThrow(/different name/);
  expect(reviewRun(p, 0, [0], [{}], new Map()).hosts).toEqual(['http://127.0.0.1:8080']);
});

it('skips a step whose condition did not match an earlier answer of the same row, and runs it when it matches', async () => {
  const p = blankProject();
  p.requests.push({ ...blankRequest() });
  const send = vi.fn(async () => reply);
  const skipped = new Map<number, StepCondition>([[1, { after: 0, equals: 404 }]]);
  let report = await runRows(p, 0, [0, 1], [{}], new Map(), 1, send, () => false, undefined, { conditions: skipped });
  expect(send).toHaveBeenCalledTimes(1);
  expect(report![1]).toMatchObject({ row: 0, index: 1, ok: true, outcome: 'notSent', status: 0 });
  expect(report![1]!.problem).toBe('Skipped: request 1 returned 200, not 404.');
  send.mockClear();
  report = await runRows(p, 0, [0, 1], [{}], new Map(), 1, send, () => false, undefined, {
    conditions: new Map([[1, { after: 0, equals: 200 }]]),
  });
  expect(send).toHaveBeenCalledTimes(2);
  expect(report!.map((r) => r.ok)).toEqual([true, true]);
});

it('repeats a waiting step at its interval until the status matches and keeps only the last answer', async () => {
  const p = blankProject();
  const answers = [202, 202, 200];
  const send = vi.fn(async () => ({ ...reply, status: answers.shift()! }));
  const report = await runRows(p, 0, [0], [{}], new Map(), 1, send, () => false, undefined, {
    waits: new Map([[0, { tries: 5, every: 10, status: 200 }]]),
  });
  expect(send).toHaveBeenCalledTimes(3);
  expect(report).toHaveLength(1);
  expect(report![0]).toMatchObject({ ok: true, status: 200, outcome: 'answered' });
});

it('refuses a wait or a condition outside its bounds before sending anything', async () => {
  const p = blankProject();
  const send = vi.fn();
  const run = (options: Parameters<typeof runRows>[9]) =>
    runRows(p, 0, [0], [{}], new Map(), 1, send as Parameters<typeof runRows>[6], () => false, undefined, options);
  await expect(run({ waits: new Map([[0, { tries: 21, every: 10, status: 200 }]]) })).rejects.toThrow(/1 to 20 tries/);
  await expect(run({ waits: new Map([[0, { tries: 20, every: 5000, status: 200 }]]) })).rejects.toThrow(
    /up to a minute in total/,
  );
  await expect(run({ conditions: new Map([[0, { after: -1, equals: 99 }]]) })).rejects.toThrow(/100 to 599/);
  expect(send).not.toHaveBeenCalled();
});

it('promises a condition only when an earlier step of the order can decide it', () => {
  const p = blankProject();
  p.requests.push({ ...blankRequest() });
  const steps = dependencies(p, 0, [0, 1], new Map(), undefined, {
    conditions: new Map<number, StepCondition>([[1, { after: 0, equals: 201 }]]),
  });
  expect(steps[1]!.gate).toBe('Runs only if request 1 returns 201');
  expect(steps[0]!.gate).toBeUndefined();
  const backward = new Map<number, StepCondition>([[0, { after: 1, equals: 201 }]]);
  expect(dependencies(p, 0, [0, 1], new Map(), undefined, { conditions: backward })[0]!.gate).toBeUndefined();
});

it('runs a gated order from the review and skips the later step when its condition is not met', async () => {
  const p = blankProject();
  p.requests.push({ ...blankRequest() });
  vi.mocked(sendApi).mockResolvedValue(reply);
  const w = mount(FolderRun, { props: { project: p, selected: 0, environment: 0, secrets: new Map() } });
  try {
    await w.get('input[aria-label="Conditions and waits"]').setValue(true);
    await w.get('select[aria-label="Condition of request 2"]').setValue('0');
    await w.get('input[aria-label="Status of the condition of request 2"]').setValue('201');
    await press(w, 'Review run');
    await press(w, 'Run');
    expect(sendApi).toHaveBeenCalledTimes(1);
    expect(w.text()).toContain('Skipped: request 1 returned 200, not 201.');
  } finally {
    w.unmount();
  }
});
