import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import SendRequest from '@/components/devtools/api/SendRequest.vue';
import { nextPage, pageCap } from '@/components/devtools/api/pages';
import type { Reply } from '@/components/devtools/api/checks';

afterEach(() => vi.restoreAllMocks());

function reply(more: Partial<Reply> = {}): Reply {
  return { status: 200, bytes: 2, elapsed: 2, headers: [], body: '{"items":[{"id":1}]}', mime: 'application/json', ...more };
}

it('finds the next page in a Link header or a next field, and refuses unsafe addresses', () => {
  expect(
    nextPage(
      reply({ headers: [['link', '<https://api.test/items?page=2>; rel="next", <https://api.test/items?page=1>; rel="prev"']] }),
    ),
  ).toBe('https://api.test/items?page=2');
  expect(nextPage(reply({ headers: [['Link', '<https://api.test/items?page=2>; rel=next']] }))).toBe(
    'https://api.test/items?page=2',
  );
  expect(nextPage(reply({ body: '{"items":[],"next":"https://api.test/items?page=9"}' }))).toBe('https://api.test/items?page=9');
  expect(nextPage(reply({ body: '{"items":[],"next":null}' }))).toBeNull();
  for (const bad of [
    reply({ headers: [['link', '<https://api.test/items?page=2>; rel="prev"']] }),
    reply({ body: '{"items":[],"next":"/items?page=2"}' }),
    reply({ body: '{"items":[],"next":"https://user:pass@api.test/items"}' }),
    reply({ body: '{"items":[],"next":"javascript:alert(1)"}' }),
  ])
    expect(nextPage(bad)).toBeNull();
});

function show(response: Reply, collect?: (link: string) => Promise<Reply>) {
  return mount(SendRequest, {
    props: { response, environment: 'local', previous: null, busy: false, problem: '', curl: '', checks: [], collect },
  });
}

it('collects the pages one review asks for into one table, and stops when the server has no more', async () => {
  const collect = vi
    .fn<(link: string) => Promise<Reply>>()
    .mockResolvedValueOnce(
      reply({ body: '{"items":[{"id":2}]}', headers: [['link', '<https://api.test/items?page=3>; rel=next']] }),
    )
    .mockResolvedValue(reply({ body: '{"items":[{"id":3}]}' }));
  const w = show(reply({ headers: [['link', '<https://api.test/items?page=2>; rel="next"']] }), collect);
  await w.get('button[aria-label="Collect all pages"]').trigger('click');
  await flushPromises();
  expect(collect).toHaveBeenCalledTimes(2);
  expect(collect).toHaveBeenLastCalledWith('https://api.test/items?page=3');
  const rows = w.findAll('table tbody tr').map((row) => row.text());
  expect(rows.join(' ')).toContain('3');
  expect(w.text()).toContain('Collected 2 extra pages · 3 rows. No further page.');
  w.unmount();
});

it('stops a collection at the page cap and says what the server may still hold', async () => {
  const next = reply({ headers: [['link', '<https://api.test/items?page=2>; rel="next"']] });
  const collect = vi.fn(async () => reply({ body: '{"items":[{"id":2}]}', headers: next.headers }));
  const w = show(next, collect);
  await w.get('button[aria-label="Collect all pages"]').trigger('click');
  await flushPromises();
  expect(collect).toHaveBeenCalledTimes(pageCap);
  expect(w.text()).toContain('Stopped at 50 pages. The server may have more.');
  w.unmount();
});

it('keeps the rows collected so far when the person stops the collection', async () => {
  const gate = { go: () => {} };
  const wait = new Promise<void>((wake) => (gate.go = wake));
  const collect = vi.fn(async () => {
    await wait;
    return reply({ body: '{"items":[{"id":2}]}' });
  });
  const w = show(reply({ headers: [['link', '<https://api.test/items?page=2>; rel="next"']] }), collect);
  await w.get('button[aria-label="Collect all pages"]').trigger('click');
  expect(w.text()).toContain('Collecting page 1 of up to 50');
  await w.get('button[aria-label="Collect all pages"]').trigger('click');
  gate.go();
  await flushPromises();
  expect(collect).toHaveBeenCalledTimes(1);
  // The page that was already on its way is kept, and no further page is asked for.
  expect(w.text()).toContain('Stopped with 1 extra page collected. The rows stay in the table.');
  expect(
    w
      .findAll('table tbody tr')
      .map((row) => row.text())
      .join(' '),
  ).toContain('2');
  w.unmount();
});

it('says what went wrong and keeps the collected rows when a page cannot be read', async () => {
  const collect = vi.fn(async (link: string) => {
    if (link.endsWith('2'))
      return reply({ body: '{"items":[{"id":2}]}', headers: [['link', '<https://api.test/items?page=3>; rel=next']] });
    throw Error('refused');
  });
  const w = show(reply({ headers: [['link', '<https://api.test/items?page=2>; rel="next"']] }), collect);
  await w.get('button[aria-label="Collect all pages"]').trigger('click');
  await flushPromises();
  expect(w.text()).toContain('Could not get page 2.');
  expect(
    w
      .findAll('table tbody tr')
      .map((row) => row.text())
      .join(' '),
  ).toContain('2');
  w.unmount();
});

it('does not offer pages when the answer has no next page, no list, or nothing to send again', () => {
  const w = show(reply());
  expect(w.find('button[aria-label="Collect all pages"]').exists()).toBe(false);
  w.unmount();
  const offered = show(reply({ headers: [['link', '<https://api.test/items?page=2>; rel="next"']] }));
  expect(offered.find('button[aria-label="Collect all pages"]').exists()).toBe(false);
  offered.unmount();
});
