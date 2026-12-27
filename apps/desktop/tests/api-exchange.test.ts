import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import * as bridge from '@/lib/bridge';
import ExchangeDialog from '@/components/devtools/api/ExchangeDialog.vue';
import { exportCollection, formats, type Collection } from '@/components/devtools/api/collection';
import { blankProject, blankRequest } from '@/components/devtools/api/request';

const marker = 'for-test-only';
afterEach(() => vi.restoreAllMocks());

function library() {
  const project = blankProject();
  project.name = 'Library';
  project.requests = [
    {
      ...blankRequest(),
      name: 'Get book',
      address: 'http://localhost:9000/books/{{id}}',
      query: [{ kind: 'plain', name: 'field', value: 'title' }],
      headers: [{ kind: 'secret', name: 'Authorization' }],
    },
    {
      ...blankRequest(),
      method: 'POST',
      name: 'New book',
      address: 'http://localhost:9000/books',
      format: 'json',
      body: '{"name":"Book"}',
      description: 'Add a book.',
    },
  ];
  project.folders = [
    ['Catalog', 'Books'],
    ['Catalog', 'Books'],
  ];
  project.environments[0]!.variables = [
    { kind: 'secret', name: 'token' },
    { kind: 'plain', name: 'id', value: '12' },
  ];
  return project;
}
it('exports real Postman 2.1 folders, an OpenAPI 3 operation with parameters and ordinary cURL examples', () => {
  const p = library();
  const postman = JSON.parse(exportCollection(p, 'Postman'));
  expect(postman.info.schema).toContain('v2.1.0');
  expect(postman.item[0].name).toBe('Catalog');
  const book = postman.item[0].item[0].item;
  expect(book[0].request.header[0].value).toBe('{{Authorization}}');
  expect(book[1].request.body.raw).toBe('{"name":"Book"}');
  expect(postman.variable[0].type).toBe('secret');
  const api = JSON.parse(exportCollection(p, 'OpenAPI'));
  expect(api.openapi).toMatch(/^3\./);
  const get = api.paths['/books/{id}'].get;
  expect(get.summary).toBe('Get book');
  expect(get.parameters).toContainEqual(expect.objectContaining({ in: 'path', name: 'id', required: true }));
  expect(get.parameters).toContainEqual(expect.objectContaining({ in: 'query', name: 'field' }));
  expect(get.servers[0].url).toBe('http://localhost:9000');
  expect(api.paths['/books'].post.requestBody.content['application/json'].example).toEqual({ name: 'Book' });
  const curl = exportCollection(p, 'cURL');
  expect(curl).toContain('curl --request');
  expect(curl).toContain('/books/12?field=title');
  expect(curl).toContain('{{Authorization}}');
  for (const f of Object.keys(formats) as (keyof typeof formats)[]) expect(exportCollection(p, f)).not.toContain(marker);
});
it('does not turn project names or request descriptions into active HTML, Markdown or PDF source', () => {
  const p = library();
  p.name = '<script>bad()</script>';
  p.requests[0]!.description = '![private](file:///outside)\n\n# New title';
  for (const f of ['HTML', 'Markdown', 'PDF'] as const) {
    const text = exportCollection(p, f);
    expect(text).not.toContain('<script>');
    expect(text).toContain('Get book');
    expect(text).toContain('Add a book.');
    if (f !== 'HTML') expect(text).not.toContain('![private](');
  }
  p.requests[0]!.query = [{ kind: 'plain', name: 'password', value: marker }];
  for (const f of Object.keys(formats) as (keyof typeof formats)[]) expect(() => exportCollection(p, f)).toThrow();
});

async function click(w: VueWrapper, label: string) {
  const b = w.findAll('button').find((b) => b.text().trim() === label);
  expect(b, label).toBeDefined();
  await b!.trigger('click');
  await flushPromises();
}

const preview: Collection = {
  project: library(),
  skippedScripts: 1,
  omitted: 2,
  skipped: ['Request 1 · Test 1 · line 2'],
  warnings: ['Unsupported scripts were left out.'],
};
const props = { project: blankProject(), mode: 'import' as const, credentials: new Map(), environment: 0 };
it('lets only the worker read a file, previews sanitized requests and unsupported steps, and waits for confirmation', async () => {
  const spy = vi.spyOn(bridge, 'call').mockImplementation((async (name: string) => {
    if (name === 'pickFiles') return [{ name: 'Library.json', handle: 'collection' }];
    return preview;
  }) as typeof bridge.call);
  const w = mount(ExchangeDialog, { props });
  try {
    expect(spy).not.toHaveBeenCalled();
    await click(w, 'Choose collection file');
    expect(spy).toHaveBeenLastCalledWith('runTool', { kind: 'api.import', handles: ['collection'], params: {} });
    expect(w.text()).toContain('Get book');
    expect(w.text()).toContain('Unsupported scripts were left out.');
    expect(w.text()).toContain('1 script line skipped');
    expect(w.text()).toContain('Request 1 · Test 1 · line 2');
    expect(w.text()).toContain('2 secret');
    expect(w.emitted('import')).toBeUndefined();
    await click(w, 'Import requests');
    expect(w.emitted('import')?.[0]?.[0]).toEqual(preview);
  } finally {
    w.unmount();
  }
});
it('clears pasted input and hides rejected credentials and private worker diagnostics', async () => {
  const spy = vi.spyOn(bridge, 'call').mockRejectedValue(new Error(marker));
  const w = mount(ExchangeDialog, { props });
  try {
    await w.get('[aria-label="Collection text"]').setValue("curl -H 'Authorization: " + marker + "' http://localhost");
    expect(spy).not.toHaveBeenCalled();
    await click(w, 'Review import');
    expect(spy).toHaveBeenCalledTimes(1);
    expect((w.get('[aria-label="Collection text"]').element as HTMLTextAreaElement).value).toBe('');
    expect(w.html()).not.toContain(marker);
    expect(w.get('[role="alert"]').text()).toContain('Check');
    expect(w.emitted('import')).toBeUndefined();
  } finally {
    w.unmount();
  }
});
it('saves a PDF through the worker and refuses a pasted known secret in any export', async () => {
  const project = library(),
    slot = project.environments[0]!.variables[0]!;
  const spy = vi
    .spyOn(bridge, 'call')
    .mockImplementation((async (name: string) =>
      name === 'pickSave' ? { grant: 'out' } : { bytes: 1000 }) as typeof bridge.call);
  const w = mount(ExchangeDialog, { props: { ...props, project, mode: 'guide', credentials: new Map([[slot, marker]]) } });
  try {
    await w.get('[aria-label="Export format"]').setValue('PDF');
    await click(w, 'Save file');
    expect(spy).toHaveBeenCalledWith('pickSave', { name: 'API.pdf' });
    expect(spy).toHaveBeenLastCalledWith('runTool', {
      kind: 'api.guide',
      handles: [],
      saveGrant: 'out',
      params: { text: expect.stringContaining('Get book') },
    });
    expect(JSON.stringify(spy.mock.calls)).not.toContain(marker);
    const p = library();
    p.name = 'Library ' + marker;
    await w.setProps({ project: p });
    expect(w.html()).not.toContain(marker);
    expect(w.get('[role="alert"]').text()).toBeTruthy();
  } finally {
    w.unmount();
  }
});
