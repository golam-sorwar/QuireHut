import { describe, expect, it, vi } from 'vitest';
import { blankProject, blankRequest, projectProblem, serializable } from '@/components/devtools/api/request';
import { checksOf, evaluate, withCaptured, type Reply } from '@/components/devtools/api/checks';
import { rearrange, runRows } from '@/components/devtools/api/runner';

const response: Reply = {
  status: 201,
  bytes: 40,
  elapsed: 20,
  headers: [['X-Page', '2']],
  body: '{"data":[{"id":9007199254740993,"name":"River"}]}',
};
const check = (kind: string, field = '', value = '') => ({ kind, field, value });
const marker = 'for-test-only';
describe('API checks and local chains', () => {
  it('checks status, elapsed time, headers and nested JSON without rounding identifiers', () => {
    const checks = [
      check('status', '', '201'),
      check('time', '', '21'),
      check('header', 'x-page', '2'),
      check('exists', 'data.0'),
      check('equals', 'data.0.id', '9007199254740993'),
      check('contains', 'data.0.name', 'iv'),
      check('kind', 'data', 'array'),
      check('count', 'data', '1'),
      check('schema', '', '{"type":"object","required":["data"]}'),
      check('capture', 'data.0.id', 'order'),
    ];
    const out = evaluate(response, checks);
    expect(out.results).toHaveLength(checks.length);
    expect(out.results.every((r) => r.ok)).toBe(true);
    expect(out.captured.get('order')).toBe('9007199254740993');
    const bad = [
      check('status', '', '202'),
      check('header', 'missing', ''),
      check('exists', 'data.1'),
      check('kind', 'data.0.id', 'string'),
      check('count', 'data', '2'),
      check('schema', '', '{"properties":{"data":{"type":"number"}}}'),
      check('capture', 'data.0', 'o'),
      check('time', '', '1'),
    ];
    expect(evaluate(response, bad).results.every((r) => !r.ok)).toBe(true);
    expect(evaluate({ ...response, body: '{"id":2,"id":3}' }, [check('capture', 'id', 'key')]).captured.size).toBe(0);
  });
  it('keeps extracted data separate from saved fields and never silently replaces a secret', () => {
    const project = blankProject(),
      env = project.environments[0]!;
    env.variables.push({ kind: 'secret', name: 'session' });
    const values = withCaptured(
      env,
      new Map([
        ['session', marker],
        ['id', '123'],
      ]),
    );
    expect(values.variables.find((v) => v.name === 'session')?.kind).toBe('secret');
    expect(JSON.stringify(values)).not.toContain(marker);
    expect(values.variables).toContainEqual({ kind: 'plain', name: 'id', value: '123' });
    expect(env.variables).toHaveLength(1);
    expect(evaluate({ ...response, body: '{"token":"abc"}' }, [check('capture', 'token', 'result')]).captured.size).toBe(0);
  });
  it('keeps checks and folders with the request through moves, removals and saves', () => {
    const p = blankProject();
    p.requests.push({ ...blankRequest(), name: 'Create' });
    p.folders = [[], ['Users', 'New']];
    checksOf(p.requests[1]!).push(check('status', '', '201'));
    rearrange(p, 1, 0);
    expect(p.requests[0]?.name).toBe('Create');
    expect(p.folders[0]).toEqual(['Users', 'New']);
    rearrange(p, 1);
    expect(serializable(p)).toEqual(p);
    expect(serializable(p).requests[0]!.checks).toEqual([check('status', '', '201')]);
  });
  it('rejects credentials in metadata, even in checks on a different request', () => {
    const p = blankProject();
    p.folders = [['Authorization: Bearer ' + marker]];
    expect(projectProblem(p)).toBeTruthy();
    p.folders = [['Users']];
    for (const c of [
      check('header', 'X-Api-Key', marker),
      check('equals', 'person.password', marker),
      check('equals', 'name', 'Bearer ' + marker),
      check('contains', 'data', 'password=' + marker),
    ]) {
      p.requests[0]!.checks = [c];
      expect(projectProblem(p), JSON.stringify(c)).toBeTruthy();
    }
    p.requests[0]!.checks = [check('capture', 'id', 'customer')];
    expect(projectProblem(p)).toBe('');
    p.folders = [[marker]];
    expect(projectProblem(p, new Map([[{ kind: 'secret', name: 'x' }, marker]]))).toBeTruthy();
  });
  it('passes captured IDs only within each ordered row, marks failures, and stops before unresolved requests', async () => {
    const p = blankProject();
    p.requests = [
      { ...blankRequest(), address: 'http://localhost/add/{{name}}' },
      { ...blankRequest(), address: 'http://localhost/{{id}}' },
    ];
    p.requests[0]!.checks = [check('capture', 'data.0.id', 'id')];
    p.requests[1]!.checks = [check('status', '', '201')];
    const send = vi.fn(async () => response);
    const rows = await runRows(p, 0, [0, 1], [{ name: 'Ada' }, { name: 'Bee' }], new Map(), 1, send, () => false);
    expect(rows.map((r) => r.ok)).toEqual([true, true, true, true]);
    expect(send.mock.calls.map((args: any) => args[0].address)).toEqual([
      'http://localhost/add/Ada',
      'http://localhost/9007199254740993',
      'http://localhost/add/Bee',
      'http://localhost/9007199254740993',
    ]);
    expect(JSON.stringify(rows)).not.toContain('River');
    send.mockClear();
    expect((await runRows(p, 0, [1], [{}], new Map(), 1, send, () => false))[0]?.ok).toBe(false);
    expect(send).not.toHaveBeenCalled();
  });
});

import { checkedReply } from '@/components/devtools/api/checks';
import { reviewRun, type RunResult } from '@/components/devtools/api/runner';
import { reportFile, reportTable, statistics } from '@/components/devtools/api/report';
import * as bridge from '@/lib/bridge';

describe('checks and captures', () => {
  it('uses the entire local schema and number spelling, and refuses duplicate, sensitive or masked values', () => {
    const reply = {
      ...response,
      body: '{"missing":null,"flag":false,"n":1.20,"key":"*","other":"Bearer private","more":"[redacted]"}',
    };
    const rules = [
      check('exists', 'missing'),
      check('kind', 'flag', 'boolean'),
      check('equals', 'n', '1.20'),
      check('capture', 'flag', 'enabled'),
    ];
    const out = evaluate(reply, rules);
    expect(out.results.every((r) => r.ok)).toBe(true);
    expect(out.captured.get('enabled')).toBe('false');
    for (const rule of [
      check('capture', 'flag', 'password'),
      check('capture', 'key', 'id'),
      check('capture', 'other', 'id'),
      check('capture', 'more', 'id'),
      check('schema', '', '{"$ref":"outside"}'),
      check('contains', 'n', ''),
    ]) {
      expect(evaluate(reply, [rule]).results[0]?.ok).toBe(false);
    }
    const masked = evaluate(response, [check('header', 'Authorization', marker)]);
    expect(JSON.stringify(masked.results)).not.toContain(marker);
    expect(withCaptured({ name: 'Stage', variables: [], protected: true }, new Map()).protected).toBe(true);
  });
  it('reads remaining pages only when a JSON check needs them and never treats truncated JSON as final', async () => {
    const page = { ...response, id: 'local', body: '{"id":', more: true, next: 6 };
    const spy = vi.spyOn(bridge, 'call').mockResolvedValue({ body: '42}', more: false, next: 9, binary: false } as never);
    try {
      expect((await checkedReply(page, [check('status', '', '201')])).body).toBe(page.body);
      expect(spy).not.toHaveBeenCalled();
      expect(evaluate({ ...page, body: '{}' }, [check('exists')]).results[0]?.ok).toBe(false);
      const full = await checkedReply(page, [check('capture', 'id', 'student')]);
      expect(full.body).toBe('{"id":42}');
      expect(evaluate(full, [check('capture', 'id', 'student')]).captured.get('student')).toBe('42');
      expect(spy).toHaveBeenCalledWith('apiStudio', { ask: { act: 'answer', id: 'local', offset: 6, limit: 262144 } });
      const huge = await checkedReply({ ...page, bytes: 10 << 20 }, [check('exists')]);
      expect(huge.more).toBe(true);
      expect(spy).toHaveBeenCalledTimes(1);
    } finally {
      spy.mockRestore();
    }
  });
});

describe('run review, scheduling and reports', () => {
  it('previews each distinct origin without credentials or paths and requires approval for protected changes', () => {
    const p = blankProject();
    p.environments[0]!.protected = true;
    p.requests = [
      { ...blankRequest(), address: 'http://localhost:{{port}}/users?x=hidden', method: 'POST' },
      { ...blankRequest(), address: 'https://example.test/people/{{student}}' },
    ];
    p.requests[0]!.checks = [check('capture', 'id', 'student')];
    const plan = reviewRun(p, 0, [0, 1], [{ port: '8001' }, { port: '8002' }], new Map());
    expect(plan.hosts).toEqual(['http://localhost:8001', 'http://localhost:8002', 'https://example.test']);
    expect(plan.changes).toEqual(['POST']);
    expect(JSON.stringify(plan)).not.toContain('hidden');
    p.requests[1]!.address = 'https://{{student}}/active';
    expect(() => reviewRun(p, 0, [0, 1], [{ port: '8001' }], new Map())).toThrow();
    p.requests[1]!.address = 'https://user:test@example.test/path';
    expect(() => reviewRun(p, 0, [1], [{}], new Map())).toThrow();
    const env = p.environments[0]!,
      slot = { kind: 'secret', name: 'host' } as const;
    env.variables = [slot];
    p.requests[1]!.address = 'https://{{host}}/';
    expect(() => reviewRun(p, 0, [1], [{}], new Map([[slot, marker]]))).toThrow();
    expect(() => reviewRun(p, 0, [0], [{ host: 'example.test', port: '9999' }], new Map())).toThrow();
    expect(() => reviewRun(p, 0, [0], [{ port: '8001', password: marker }], new Map())).toThrow();
  });
  it('runs at most 50 rows at once and keeps each row ordered, including after a failed check unless stop was chosen', async () => {
    const p = blankProject();
    p.requests = [
      { ...blankRequest(), address: 'http://localhost/first/{{id}}' },
      { ...blankRequest(), address: 'http://localhost/second/{{id}}' },
    ];
    const rows = Array.from({ length: 100 }, (_, i) => ({ id: String(i) }));
    let active = 0,
      peak = 0;
    const calls: string[] = [];
    const send = vi.fn(async ({ address }: { address: string }) => {
      calls.push(address);
      peak = Math.max(peak, ++active);
      await Promise.resolve();
      active--;
      return { ...response, status: address.endsWith('/first/1') ? 400 : 201 };
    });
    const results = await runRows(p, 0, [0, 1], rows, new Map(), 50, send, () => false);
    expect(peak).toBe(50);
    expect(results).toHaveLength(200);
    expect(results.filter((r) => !r.ok).map((r) => r.row)).toEqual([1]);
    for (const { id } of rows)
      expect(calls.indexOf('http://localhost/first/' + id)).toBeLessThan(calls.indexOf('http://localhost/second/' + id));
    const stopped = await runRows(p, 0, [0, 1], rows, new Map(), 1, send, () => false, undefined, { stopOnFailure: true });
    expect(stopped).toHaveLength(3);
    await expect(runRows(p, 0, [0], rows, new Map(), 51, send, () => false)).rejects.toThrow();
    await expect(runRows(p, 0, [0, 1], Array(5001).fill({}), new Map(), 1, send, () => false)).rejects.toThrow();
  });
  it('blocks stale captures, unexpected hosts and misreported success without exposing the failure text', async () => {
    const p = blankProject();
    p.requests = [blankRequest(), { ...blankRequest(), address: 'http://localhost/{{student}}' }];
    p.requests[0]!.checks = [check('capture', 'missing', 'student')];
    const send = vi.fn(async () => response);
    const results = await runRows(p, 0, [0, 1], [{ student: 'stale' }], new Map(), 1, send, () => false);
    expect(results.every((r) => !r.ok)).toBe(true);
    expect(send).toHaveBeenCalledTimes(1);
    send.mockClear();
    const bad = await runRows(p, 0, [0], [{}], new Map(), 1, send, () => false, undefined, { hosts: ['https://example.test'] });
    expect(bad[0]?.ok).toBe(false);
    expect(send).not.toHaveBeenCalled();
    const failed = await runRows(
      p,
      0,
      [0],
      [{}],
      new Map(),
      1,
      async () => {
        throw Error(marker);
      },
      () => false,
    );
    expect(JSON.stringify(failed)).not.toContain(marker);
  });
  it('reports the true median, serializes inert HTML, table and JUnit and drops private request and error text', () => {
    const rows: RunResult[] = [12, 10, 26, 40].map((elapsed, row) => ({
      row,
      index: 0,
      status: row ? 200 : 502,
      elapsed,
      ok: !!row,
      problem: marker + ' <script>bad()</script>',
    }));
    expect(statistics(rows)).toMatchObject({ passed: 3, failed: 1, middle: 19, slowest: 40 });
    const table = reportTable(rows);
    expect(table.rows).toHaveLength(4);
    expect(JSON.stringify(table)).not.toContain(marker);
    const csv = reportFile(rows, 'csv'),
      html = reportFile(rows, 'html'),
      junit = reportFile(rows, 'xml');
    expect(csv.trim().split(/\r?\n/)).toHaveLength(5);
    expect(new DOMParser().parseFromString(html, 'text/html').querySelectorAll('tbody tr')).toHaveLength(4);
    expect(junit).toContain('failures="1"');
    expect(junit.match(/<testcase /g)).toHaveLength(4);
    expect(junit).toContain('time="0.012"');
    for (const file of [csv, html, junit]) {
      expect(file).not.toContain(marker);
      expect(file).not.toContain('<script>');
    }
  });
});
it('uses the nearest folder sign-in for each row and never includes credentials in the plan or report', async () => {
  const p = blankProject(),
    slot = { kind: 'secret', name: 'login' } as const;
  p.folders = [['People', 'Roster']];
  p.groups = [
    { path: ['People'], signIn: { kind: 'key', header: 'X-Private', slot: 'login' } },
    { path: ['People', 'Roster'], signIn: { kind: 'bearer', slot: 'login' } },
  ];
  p.environments[0]!.variables.push(slot);
  const secrets = new Map([[slot, marker]]);
  const plan = reviewRun(p, 0, [0], [{}], secrets);
  const send = vi.fn(async (_request: (typeof p.requests)[number]) => response);
  const results = await runRows(p, 0, [0], [{}], secrets, 1, send, () => false);
  expect(send.mock.calls[0]?.[0].headers).toContainEqual({ kind: 'plain', name: 'Authorization', value: 'Bearer ' + marker });
  expect(JSON.stringify({ plan, results, p })).not.toContain(marker);
});
