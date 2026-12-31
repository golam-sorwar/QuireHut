import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import * as bridge from '@/lib/bridge';
import ExchangeDialog from '@/components/devtools/api/ExchangeDialog.vue';
import { appendRequests, exportCollection, formats, type Collection } from '@/components/devtools/api/collection';
import { blankProject, blankRequest } from '@/components/devtools/api/request';
import { applyUpdates, compareImport } from '@/components/devtools/api/importReview';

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
it('adds reviewed requests without replacing edits or borrowing variables or sign-in', async () => {
  const project = blankProject();
  const first = project.requests[0]!;
  first.name = 'My changes';
  project.groups = [{ path: ['Imported'], signIn: { kind: 'bearer', slot: 'key' } }];
  const source = library();
  source.requests[0]!.checks = [{ kind: 'status', field: '', value: '200' }];
  const captured = new Map([[0, new Map([['id', marker]])]]);
  const append = (incoming: typeof project) => appendRequests(project, incoming, [], captured);
  vi.spyOn(bridge, 'call').mockResolvedValueOnce({ ...preview, project: source });
  const w = mount(ExchangeDialog, { props: { ...props, project, append } });
  await w.get('[aria-label="Collection text"]').setValue('synthetic');
  await click(w, 'Review import');
  await click(w, 'Add to this project');
  expect(w.text()).toContain('could share variables');
  expect(w.text()).not.toContain(marker);
  expect(project.requests).toHaveLength(1);
  captured.clear();
  await click(w, 'Add to this project');
  expect(project.requests[0]).toBe(first);
  expect(project.requests.map((request) => request.name)).toEqual(['My changes', 'Get book', 'New book']);
  expect(project.folders?.[1]).toEqual(['Imported 2', 'Catalog', 'Books']);
  expect(project.requests.map((request) => request.checks)).toEqual([undefined, source.requests[0]!.checks, undefined]);
  expect(project.environments).toEqual(blankProject().environments);
  expect(w.emitted('import')).toBeUndefined();
  w.unmount();
});
it('compares a local update by method and path and adds only new requests after review', async () => {
  const project = library();
  const edited = project.requests[1]!;
  edited.body = '{"name":"My edited book"}';
  project.requests[1]!.checks = [{ kind: 'status', field: '', value: '201' }];
  project.requests.push({ ...blankRequest(), name: 'My lookup', address: '{{base}}/lookup' });
  const credentials = new Map([[project.requests[0]!.headers[0]!, marker]]);
  const before = structuredClone(project);
  const source = library();
  source.requests.splice(1, 0, { ...blankRequest(), name: 'List books', address: 'http://localhost:9000/books' });
  source.folders!.splice(1, 0, ['Lists']);
  source.requests[1]!.checks = [{ kind: 'status', field: '', value: '200' }];
  const spy = vi
    .spyOn(bridge, 'call')
    .mockResolvedValueOnce([{ handle: 'description' }])
    .mockResolvedValueOnce({
      ...preview,
      project: source,
    });
  const append = vi.fn((incoming: typeof project) => appendRequests(project, incoming, [marker], new Map()));
  const w = mount(ExchangeDialog, { props: { ...props, project, credentials, append } });
  try {
    await click(w, 'Choose collection file');
    await click(w, 'Compare with this project');
    expect(spy).toHaveBeenLastCalledWith('runTool', { kind: 'api.import', handles: ['description'], params: {} });
    const rows = w
      .get('[aria-label="Request comparison"]')
      .findAll('li')
      .map((row) => row.text());
    expect(rows).toEqual(
      expect.arrayContaining([
        expect.stringMatching(/Match.*Get book/),
        expect.stringMatching(/Addition.*List books/),
        expect.stringMatching(/Conflict.*New book.*body.*checks/),
        expect.stringMatching(/Omission.*My lookup/),
      ]),
    );
    expect(w.text()).toContain('1 script line skipped');
    expect(w.text()).toContain('2 secret values left out');
    expect(w.html()).not.toContain(marker);
    expect(w.html()).not.toContain('My edited book');
    expect(project).toEqual(before);
    expect(append).not.toHaveBeenCalled();
    await click(w, 'Add new requests');
    expect(append).toHaveBeenCalledTimes(1);
    expect(project.requests).toEqual([...before.requests, source.requests[1]]);
    expect(project.requests[1]).toBe(edited);
    expect(project.folders?.[3]).toEqual(['Imported', 'Lists']);
    expect(project.environments).toEqual(before.environments);
    expect(credentials.get(project.requests[0]!.headers[0]!)).toBe(marker);
    expect(spy).toHaveBeenCalledTimes(2);
    expect(w.emitted('import')).toBeUndefined();
  } finally {
    w.unmount();
  }
});
it('does not guess between duplicate operations or change anything when the comparison is cancelled', async () => {
  const project = library();
  project.requests.push({ ...project.requests[0]!, name: 'Another lookup', address: '{{base}}/books/{{number}}?lang=en' });
  const before = structuredClone(project);
  const source = library();
  source.requests[1]!.address = 'https://example.test/books';
  source.requests.push(...[1, 2].map((n) => ({ ...blankRequest(), name: 'List ' + n, address: '{{server}}/list' })));
  const spy = vi.spyOn(bridge, 'call').mockResolvedValueOnce({ ...preview, project: source });
  const append = vi.fn();
  const w = mount(ExchangeDialog, { props: { ...props, project, append } });
  try {
    await w.get('[aria-label="Collection text"]').setValue('synthetic');
    await click(w, 'Review import');
    await click(w, 'Compare with this project');
    expect(w.text()).toContain('4 conflicts');
    expect(w.text()).toContain('Repeated in this project');
    expect(w.text()).toContain('Repeated in the import');
    expect(w.text()).toContain('address');
    expect(w.text()).not.toContain('Add new requests');
    await click(w, 'Cancel');
    expect(w.emitted('close')).toHaveLength(1);
    expect(w.emitted('import')).toBeUndefined();
    expect(append).not.toHaveBeenCalled();
    expect(project).toEqual(before);
    expect(spy).toHaveBeenCalledTimes(1);
  } finally {
    w.unmount();
  }
});
it('keeps the comparison open when a new request could borrow a project secret', async () => {
  const project = library();
  const before = structuredClone(project);
  const source = blankProject();
  source.requests[0]!.address = '{{token}}/lookup';
  vi.spyOn(bridge, 'call').mockResolvedValueOnce({ ...preview, project: source });
  const append = (incoming: typeof project) => appendRequests(project, incoming, [marker], new Map());
  const w = mount(ExchangeDialog, { props: { ...props, project, credentials: [marker], append } });
  try {
    await w.get('[aria-label="Collection text"]').setValue('synthetic');
    await click(w, 'Review import');
    await click(w, 'Compare with this project');
    await click(w, 'Add new requests');
    expect(w.get('[role="alert"]').text()).toContain('could share variables');
    expect(w.html()).not.toContain(marker);
    await click(w, 'Back to import');
    expect(w.find('[role="alert"]').exists()).toBe(false);
    expect(w.text()).toContain('Add to this project');
    expect(w.emitted('import')).toBeUndefined();
    expect(project).toEqual(before);
  } finally {
    w.unmount();
  }
});
it('updates an existing request’s address and headers only after the person confirms each change, and keeps its checks', async () => {
  const project = library();
  project.requests[0]!.checks = [{ kind: 'status', field: '', value: '418' }];
  const before = structuredClone(project);
  const source = library();
  // The same method and path keep the operation identifiable while the address and headers differ.
  source.requests[0]!.address = 'https://api.example.test/books/{{id}}';
  source.requests[0]!.headers = [
    { kind: 'secret', name: 'Authorization' },
    { kind: 'plain', name: 'X-Trace', value: 'demo' },
  ];
  vi.spyOn(bridge, 'call').mockResolvedValueOnce({ ...preview, project: source });
  const w = mount(ExchangeDialog, { props: { ...props, project } });
  try {
    await w.get('[aria-label="Collection text"]').setValue('synthetic');
    await click(w, 'Review import');
    await click(w, 'Compare with this project');
    expect(w.text()).toContain('1 conflict');
    expect(w.text()).toContain('Differs from request 1: address, headers, checks.');
    expect(project).toEqual(before);
    expect(w.findAll('button').some((b) => b.text().startsWith('Update'))).toBe(false);
    await w.get('[aria-label="Use imported address and headers for request 1"]').setValue(true);
    await click(w, 'Update 1 chosen request');
    expect(project.requests[0]!.address).toBe('https://api.example.test/books/{{id}}');
    expect(project.requests[0]!.headers).toEqual(source.requests[0]!.headers);
    expect(project.requests[0]!.method).toBe('GET');
    expect(project.requests[0]!.name).toBe('Get book');
    expect(project.requests[0]!.checks).toEqual([{ kind: 'status', field: '', value: '418' }]);
    expect(project.requests[1]).toEqual(before.requests[1]);
    expect(w.text()).toContain('Updated 1 request from the import. Their checks and other settings stayed.');
    expect(w.emitted('import')).toBeUndefined();
  } finally {
    w.unmount();
  }
});

it('offers no confirmed update for a request that differs only outside its address and headers', async () => {
  const project = library();
  const source = library();
  source.requests[1]!.body = '{"name":"Renamed"}';
  const before = structuredClone(project);
  vi.spyOn(bridge, 'call').mockResolvedValueOnce({ ...preview, project: source });
  const w = mount(ExchangeDialog, { props: { ...props, project } });
  try {
    await w.get('[aria-label="Collection text"]').setValue('synthetic');
    await click(w, 'Review import');
    await click(w, 'Compare with this project');
    expect(w.text()).toContain('Differs from request 2: body.');
    expect(w.find('[aria-label^="Use imported"]').exists()).toBe(false);
    await click(w, 'Cancel');
    expect(project).toEqual(before);
  } finally {
    w.unmount();
  }
});

it('keeps every part of a request except the address and headers an update was confirmed for', () => {
  const project = library();
  const source = library();
  source.requests[0]!.address = 'https://api.example.test/books/{{id}}';
  source.requests[0]!.headers = [{ kind: 'plain', name: 'Accept', value: 'text/plain' }];
  const checks = [{ kind: 'status', field: '', value: '200' }];
  project.requests[0]!.checks = checks.map((check) => ({ ...check }));
  const before = structuredClone(project);
  applyUpdates(project, source, compareImport(project, source).updates);
  expect(project.requests[0]!.address).toBe('https://api.example.test/books/{{id}}');
  expect(project.requests[0]!.headers).toEqual(source.requests[0]!.headers);
  expect(project.requests[0]!.checks).toEqual(checks);
  expect(project.requests[1]).toEqual(before.requests[1]);
  expect(project.environments).toEqual(before.environments);
});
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
it('includes only chosen requests in guides, in project order with their own folders and masked fields', () => {
  const project = library();
  project.requests.push({ ...blankRequest(), name: 'Find author', address: '{{base}}/authors' });
  project.folders = [['Books'], ['Private'], ['Authors']];
  const before = structuredClone(project);
  const selected = new Set([2, 0]);
  for (const format of ['Markdown', 'HTML', 'PDF'] as const) {
    const guide = exportCollection(project, format, 0, selected);
    expect(guide).toContain('Books / Get book');
    expect(guide).toContain('Authorization: {{Authorization}}');
    expect(guide).toContain('Authors / Find author');
    expect(guide.indexOf('Get book')).toBeLessThan(guide.indexOf('Find author'));
    expect(guide).not.toMatch(/Private|New book|Add a book|POST|"name"|&quot;name/);
  }
  for (const format of ['OpenAPI', 'Postman', 'cURL'] as const) {
    expect(exportCollection(project, format, 0, selected)).toBe(exportCollection(project, format));
  }
  expect(project).toEqual(before);
});
it('previews and saves the same selection, and never falls back to all requests for an empty guide', async () => {
  const project = library();
  const spy = vi.spyOn(bridge, 'call').mockResolvedValueOnce({ grant: 'out' }).mockResolvedValueOnce({ bytes: 100 });
  const w = mount(ExchangeDialog, { props: { ...props, project, mode: 'guide' } });
  try {
    const output = () => w.get('textarea').element.value;
    const format = w.get('[aria-label="Export format"]');
    expect(output()).toBe(exportCollection(project, 'Markdown'));
    expect(w.get('legend').text()).toContain('Requests in guide');
    const [all, first, second] = w.findAll('input[type="checkbox"]');
    expect(first!.element.parentElement?.textContent).toContain('Get book');
    await all!.setValue(false);
    expect(output()).toBe('');
    expect(w.get('[role="alert"]').text()).toContain('Choose at least one request');
    for (const label of ['Copy text', 'Save file']) {
      expect(
        w
          .findAll('button')
          .find((b) => b.text() === label)
          ?.attributes('disabled'),
      ).toBeDefined();
    }
    await second!.setValue(true);
    expect(output()).toContain('New book');
    expect(output()).not.toContain('Get book');
    await format.setValue('Postman');
    expect(w.find('fieldset').exists()).toBe(false);
    expect(output()).toBe(exportCollection(project, 'Postman'));
    await format.setValue('PDF');
    expect(output()).toContain('Add a book.');
    expect(output()).not.toContain('Get book');
    expect(spy).not.toHaveBeenCalled();
    await click(w, 'Save file');
    expect(spy).toHaveBeenLastCalledWith('runTool', {
      kind: 'api.guide',
      handles: [],
      saveGrant: 'out',
      params: { text: output() },
    });
    await w.get('input[type="checkbox"]').setValue(true);
    expect(output()).toBe(exportCollection(project, 'PDF'));
    expect(w.text()).not.toContain('Saved');
  } finally {
    w.unmount();
  }
});
it('blocks the entire guide and its request labels if an omitted request contains a known secret', async () => {
  const project = library();
  project.requests[0]!.name = marker;
  const w = mount(ExchangeDialog, { props: { ...props, project, mode: 'guide', credentials: [] } });
  try {
    await w.findAll('input[type="checkbox"]')[1]!.setValue(false);
    await w.setProps({ credentials: [marker] });
    expect(w.html()).not.toContain(marker);
    expect(w.get('textarea').element.value).toBe('');
    expect(w.get('[role="alert"]').text()).toContain('secret');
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
