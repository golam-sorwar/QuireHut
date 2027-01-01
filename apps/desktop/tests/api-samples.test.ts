import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { reactive } from 'vue';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as bridge from '@/lib/bridge';
import type { ApiProject } from '@/bindings/ApiProject';
import SampleData from '@/components/devtools/api/SampleData.vue';
import MockServer from '@/components/devtools/api/MockServer.vue';
import ServerStatus from '@/components/devtools/api/ServerStatus.vue';
import { blankProject } from '@/components/devtools/api/request';
import { mock } from '@/components/devtools/api/mock';

const calls: any[] = [];
let project: ApiProject;
let generate: (args: any) => unknown;
beforeEach(() => {
  calls.length = 0;
  project = reactive(blankProject());
  Object.assign(mock, { port: null, activity: [], busy: false, warning: '' });
  generate = () => ({
    tables: [
      { name: 'customers', rows: [{ id: 1, name: 'Taylor' }] },
      { name: 'orders', rows: [{ id: 2, customer_id: 1 }] },
    ],
  });
  vi.spyOn(bridge, 'call').mockImplementation((async (name: string, args: any) => {
    calls.push(JSON.parse(JSON.stringify({ name, ...args })));
    if (name === 'pickFiles') return [{ name: 'Private.csv', handle: 'input' }];
    if (name === 'pickSave') return { grant: 'chosen' };
    if (args.kind === 'api.shape')
      return {
        seed: 1,
        tables: [
          {
            name: 'records',
            rows: 10,
            fields: [
              { name: 'total', kind: 'decimal', min: null, max: null, empty: 0, unique: false, reference: null, choices: [] },
            ],
          },
        ],
      };
    if (args.kind === 'api.sample') return args.saveGrant ? { bytes: 256 } : generate(args);
    if (args.kind === 'api.cancel') return true;
    if (args.ask.act === 'start')
      return { port: 49319, activity: [{ method: 'GET', route: '/customers/:id', status: 200, body: 'private' }] };
    if (args.ask.act === 'reset') return { port: 49319, activity: [] };
    return { port: null, activity: [] };
  }) as typeof bridge.call);
});
afterEach(() => vi.restoreAllMocks());

async function press(w: VueWrapper<any>, text: string) {
  const b = w.findAll('button').find((b) => b.text().trim() === text || b.attributes('aria-label') === text);
  expect(b, text).toBeDefined();
  await b!.trigger('click');
  await flushPromises();
}

describe('Sample data', () => {
  it('generates a linked example, renames references and saves each format via a file grant', async () => {
    const w = mount(SampleData, { props: { project } });
    expect(project.samples.tables).toHaveLength(0);
    await press(w, 'Create linked tables');
    const [customers, orders] = project.samples.tables;
    expect(customers?.rows).toBe(50);
    expect(orders?.rows).toBe(80);
    expect(orders?.fields.find((f) => f.kind === 'link')?.reference).toBe('customers.id');
    await press(w, 'Generate rows');
    expect(calls.at(-1)).toMatchObject({
      kind: 'api.sample',
      handles: [],
      params: { definition: project.samples, format: 'json' },
    });
    expect(w.text()).toContain('Taylor');
    for (const format of ['csv', 'jsonl', 'xlsx', 'sql', 'json']) {
      await w.get('[aria-label="Export format"]').setValue(format);
      await press(w, 'Export data');
      expect(calls.at(-1)).toMatchObject({ saveGrant: 'chosen', params: { format, definition: project.samples } });
      if (['csv', 'jsonl', 'xlsx'].includes(format)) expect(calls.at(-1).params.table).toBe('customers');
    }
    await w.get('[aria-label="Table name"]').setValue('clients');
    expect(orders?.fields.find((f) => f.kind === 'link')?.reference).toBe('clients.id');
    expect(w.text()).not.toContain('Taylor');
    w.unmount();
  });
  it('imports only a file shape and supports a weighted field and date bounds', async () => {
    const w = mount(SampleData, { props: { project } });
    await press(w, 'Use file structure');
    expect(calls.at(-1)).toMatchObject({ kind: 'api.shape', handles: ['input'] });
    expect(JSON.stringify(project)).not.toContain('Private');
    const kind = w.get('[aria-label="Field 1 type"]');
    await kind.setValue('choice');
    await w.get('[aria-label="Choice 1 value"]').setValue('large');
    await w.get('[aria-label="Choice 1 weight"]').setValue(3);
    const field = project.samples.tables[0]!.fields[0]!;
    expect(field.choices[0]).toEqual({ value: 'large', weight: 3 });
    await kind.setValue('date');
    await w.get('[aria-label="Field 1 minimum"]').setValue('1970-01-03');
    expect(field.min).toBe(2);
    expect(field.choices).toEqual([]);
    w.unmount();
  });
  it('adds the linked tables of an API description beside the others and keeps their links', async () => {
    const w = mount(SampleData, { props: { project } });
    await press(w, 'Create linked tables');
    const field = (name: string, kind: string, reference: string | null = null) => ({
      ...{ name, kind, reference, min: null, max: null, empty: 0, unique: false, choices: [] },
    });
    const found = {
      definition: {
        seed: 1,
        tables: [
          { name: 'customers', rows: 10, fields: [field('id', 'sequence')] },
          { name: 'visits', rows: 10, fields: [field('customer', 'link', 'customers.id')] },
        ],
      },
      links: 1,
      leftOut: 2,
    };
    const call = vi.mocked(bridge.call).getMockImplementation()!;
    let answer: () => unknown = () => found;
    vi.mocked(bridge.call).mockImplementation((async (name: any, args: any) =>
      args?.params?.description ? answer() : call(name, args)) as typeof bridge.call);
    await press(w, 'Use API description');
    expect(project.samples.tables.map((t) => t.name)).toEqual(['customers', 'orders', 'customers2', 'visits']);
    expect(project.samples.tables[3]!.fields[0]!.reference).toBe('customers2.id');
    expect(project.samples.tables[1]!.fields.find((f) => f.kind === 'link')?.reference).toBe('customers.id');
    expect(w.text()).toContain('Added 2 tables with 1 link');
    expect(w.text()).toContain('2 parts left out');
    answer = () => {
      throw new bridge.AppError({ code: 'invalidRequest', detail: 'Choose an OpenAPI 3 description.' });
    };
    await press(w, 'Use API description');
    expect(project.samples.tables).toHaveLength(4);
    expect(w.text()).toContain('Choose an OpenAPI 3 description.');
    w.unmount();
  });
  it('only uses CSV headings when chosen for that sample', async () => {
    const w = mount(SampleData, { props: { project } });
    await press(w, 'Use file structure');
    expect(calls.at(-1)?.params.csvHeadings).toBe(false);
    await w.get('[aria-label="Use first row as CSV headings"]').setValue(true);
    await press(w, 'Use file structure');
    expect(calls.at(-1)?.params.csvHeadings).toBe(true);
    await press(w, 'Use file structure');
    expect(calls.at(-1)?.params.csvHeadings).toBe(false);
    w.unmount();
  });
  it('previews at most forty rows and retains the full count', async () => {
    generate = () => ({
      tables: [{ name: 'customers', rows: Array.from({ length: 51 }, (_, id) => ({ id, name: 'Row ' + id })) }],
    });
    const w = mount(SampleData, { props: { project } });
    await press(w, 'Create linked tables');
    await press(w, 'Generate rows');
    expect(w.findAll('tbody tr')).toHaveLength(40);
    expect(w.text()).toContain('51 rows');
    expect(w.text()).not.toContain('Row 50');
    w.unmount();
  });

  it('cancels the correct job and ignores late rows', async () => {
    let finish!: (value: unknown) => void;
    generate = () => new Promise((resolve) => (finish = resolve));
    const w = mount(SampleData, { props: { project } });
    await press(w, 'Create linked tables');
    await press(w, 'Generate rows');
    const job = calls.at(-1).params.job;
    expect(job).toBeTruthy();
    await press(w, 'Cancel');
    expect(calls.at(-1)).toMatchObject({ kind: 'api.cancel', params: { job } });
    finish({ tables: [{ name: 'customers', rows: [{ name: 'Old reply' }] }] });
    await flushPromises();
    expect(w.text()).not.toContain('Old reply');
    w.unmount();
  });
});

describe('Mock server', () => {
  it('only starts on request, shares the local address and resets data without exposing bodies', async () => {
    const sample = mount(SampleData, { props: { project } });
    await press(sample, 'Create linked tables');
    const w = mount(MockServer, { props: { project } });
    const status = mount(ServerStatus, { props: { project } });
    await flushPromises();
    await press(w, 'Add table routes');
    expect(calls.some((c) => c.ask?.act === 'start')).toBe(false);
    expect(project.routes.map((r) => r.method + ' ' + r.path)).toEqual(
      expect.arrayContaining(['GET /customers', 'POST /customers', 'PATCH /customers/:id', 'DELETE /customers/:id']),
    );
    await press(w, 'Start server');
    expect(calls.at(-1).ask).toMatchObject({ act: 'start', port: 0, samples: project.samples, routes: project.routes });
    expect(status.get('[aria-label="Server address"]').text()).toBe('http://127.0.0.1:49319');
    expect(w.text()).toContain('/customers/:id');
    expect(w.text()).not.toContain('private');
    expect(JSON.stringify(mock.activity)).not.toContain('private');
    await press(w, 'Reset scenario');
    expect(calls.at(-1).ask.act).toBe('reset');
    await press(status, 'Stop server');
    expect(mock.port).toBeNull();
    expect(project.samples.tables).toHaveLength(2);
    sample.unmount();
    w.unmount();
    status.unmount();
  });
  it('supports fixed errors and a delay and rejects credential-bearing reply headers', async () => {
    const w = mount(MockServer, { props: { project } });
    await press(w, 'Add route');
    await w.get('[aria-label="Path"]').setValue('/orders/:id');
    await w.get('[aria-label="Delay in milliseconds"]').setValue(450);
    const errors = w.get('[aria-label="Error response"]');
    for (const status of [400, 401, 422, 429, 500, 404]) {
      await errors.setValue(String(status));
      expect(project.routes[0]?.status).toBe(status);
    }
    expect(project.routes[0]).toMatchObject({ status: 404, path: '/orders/:id', delay: 450, table: null });
    expect(project.routes[0]?.body).toContain('Not found');
    await press(w, 'Add response header');
    await w.get('[aria-label="Response header 1 name"]').setValue('Authorization');
    expect(w.get('[aria-label="Response header 1 value"]').attributes('disabled')).toBeDefined();
    expect(w.text()).toContain('secret');
    w.unmount();
  });
});

it('never starts a route with literal credentials or sends its private contents to the broker', async () => {
  const w = mount(MockServer, { props: { project } });
  await press(w, 'Add route');
  const route = project.routes[0]!;
  const good = { ...route };
  const blocked = async () => {
    await w.vm.$nextTick();
    expect(w.get('[role="alert"]').text()).toContain('secret');
    expect(w.text()).not.toContain('private-synthetic');
    await press(w, 'Start server');
    expect(calls.some((c) => c.ask?.act === 'start')).toBe(false);
  };
  for (const bad of [
    { body: '{"user":[{"password":"private-synthetic"}]}' },
    { path: '/orders?token=private-synthetic' },
    { path: '/api/token/private-synthetic' },
    { path: '/api/%74oken/private-synthetic' },
    { headers: [{ kind: 'plain', name: 'X-Profile', value: 'Bearer private-synthetic' }] },
  ]) {
    Object.assign(route, good, bad);
    await blocked();
  }
  Object.assign(route, good, { path: '/token/:id', body: '{"item":"{id}"}' });
  await w.vm.$nextTick();
  await press(w, 'Start server');
  expect(calls.at(-1)?.ask?.act).toBe('start');
  w.unmount();
});
