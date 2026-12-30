import { mount, flushPromises } from '@vue/test-utils';
import { reactive } from 'vue';
import { afterEach, expect, it, vi } from 'vitest';
import * as bridge from '@/lib/bridge';
import { blankRequest } from '@/components/devtools/api/request';
import BodyEditor from '@/components/devtools/api/BodyEditor.vue';
import AnswerViewer from '@/components/devtools/api/AnswerViewer.vue';

afterEach(() => vi.restoreAllMocks());
it('keeps form entries and attachments separate from saved and hidden request data', async () => {
  const request = reactive(blankRequest()),
    uploads = reactive<{ handle: string; field: string }[]>([]),
    credentials = new Map();
  vi.spyOn(bridge, 'call').mockResolvedValue([{ name: 'receipt.png', handle: 'picked', bytes: 10 }]);
  const w = mount(BodyEditor, { props: { request, credentials, uploads } });
  await w.get('[aria-label="Body type"]').setValue('multipart');
  await w.get('button[aria-label="Attach file"]').trigger('click');
  await flushPromises();
  expect(w.text()).toContain('receipt.png');
  expect(uploads).toEqual([{ field: 'file', handle: 'picked' }]);
  expect(JSON.stringify(request)).not.toContain('picked');
  await w.get('input[aria-label="File field 1"]').setValue('receipt');
  expect(uploads[0]?.field).toBe('receipt');
  await w.get('[aria-label="Body type"]').setValue('graphql');
  expect(uploads).toEqual([]);
  await w.get('[aria-label="GraphQL variables"]').setValue('{"id":2}');
  expect(request.variables).toBe('{"id":2}');
  await w.get('[aria-label="Wait limit in seconds"]').setValue(12);
  expect(request.timeout).toBe(12);
  w.unmount();
});

const reply = { id: 'a', mime: 'text/html', binary: false, more: true, body: '<script>unsafe()</script>', next: 25, bytes: 46 };
it('keeps HTML inert, requests just the next window and can navigate back', async () => {
  const send = vi.spyOn(bridge, 'call').mockResolvedValue({ body: 'next report', next: 36, more: false });
  const w = mount(AnswerViewer, { props: { response: reply, environment: 'local', tab: 'Body' } });
  expect(w.find('script').exists()).toBe(false);
  expect(w.text()).toContain('<script>');
  await w.get('[aria-label="Next part"]').trigger('click');
  await flushPromises();
  expect(send).toHaveBeenCalledWith('apiStudio', { ask: { act: 'answer', id: 'a', offset: 25, limit: 65536 } });
  expect(w.text()).toContain('next report');
  await w.get('[aria-label="Previous part"]').trigger('click');
  await flushPromises();
  expect(w.text()).toContain('<script>');
  w.unmount();
});
it('uses only worker-rendered pixels for pictures and PDF pages', async () => {
  const send = vi.spyOn(bridge, 'call').mockResolvedValue({ dataUrl: 'data:image/png;base64,AAAA', pages: 2 });
  const w = mount(AnswerViewer, {
    props: { response: { ...reply, mime: 'application/pdf', binary: true }, environment: 'local', tab: 'Body' },
  });
  await flushPromises();
  expect(send).toHaveBeenCalledWith('apiStudio', { ask: { act: 'preview', id: 'a', page: 0 } });
  expect(w.get('img').attributes('src')).toBe('data:image/png;base64,AAAA');
  await w.get('[aria-label="Next page"]').trigger('click');
  await flushPromises();
  expect(send).toHaveBeenCalledWith('apiStudio', { ask: { act: 'preview', id: 'a', page: 1 } });
  expect(w.text()).not.toContain('<script>');
  w.unmount();
});
it('lists and deletes scoped cookies without their values', async () => {
  const cookie = { name: 'session', origin: 'https://example.test', path: '/orders', secure: true, httpOnly: true };
  const send = vi.spyOn(bridge, 'call').mockResolvedValueOnce([cookie]).mockResolvedValueOnce(true).mockResolvedValueOnce([]);
  const w = mount(AnswerViewer, { props: { response: reply, environment: 'local', tab: 'Cookies' } });
  await flushPromises();
  expect(w.text()).toContain('session');
  await w.get('[aria-label="Delete cookie session"]').trigger('click');
  await flushPromises();
  expect(send).toHaveBeenCalledWith('apiStudio', {
    ask: { act: 'deleteCookie', environment: 'local', origin: cookie.origin, path: cookie.path, name: cookie.name },
  });
  expect(w.text()).toContain('No cookies');
  w.unmount();
});

it('opening form and file bodies leaves the project unchanged until an edit', async () => {
  const request = reactive({ ...blankRequest(), format: 'form' }),
    uploads = reactive<{ handle: string; field: string }[]>([]),
    credentials = new Map();
  const before = JSON.stringify(request);
  const w = mount(BodyEditor, { props: { request, credentials, uploads } });
  expect(JSON.stringify(request)).toBe(before);
  await w.get('button').trigger('click');
  await w.get('input[aria-label="Field 1 name"]').setValue('student');
  await w.get('input[aria-label="Field 1 value"]').setValue('0012');
  expect(request.fields).toEqual([{ name: 'student', kind: 'plain', value: '0012' }]);
  await w.get('[aria-label="Body type"]').setValue('file');
  vi.spyOn(bridge, 'call').mockResolvedValue([{ name: 'too big.jpg', handle: 'opaque', bytes: 100 * 1024 * 1024 + 1 }]);
  await w.get('[aria-label="Attach file"]').trigger('click');
  await flushPromises();
  expect(w.get('[role="alert"]').text()).toContain('100 MiB');
  expect(uploads).toEqual([]);
  w.unmount();
});
it('late previews cannot replace a different answer', async () => {
  let finish!: (value: unknown) => void;
  vi.spyOn(bridge, 'call').mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
  const w = mount(AnswerViewer, {
    props: { response: { ...reply, mime: 'image/png', binary: true }, environment: 'local', tab: 'Body' },
  });
  await w.setProps({ response: { ...reply, id: 'new', body: 'new response' } });
  finish({ dataUrl: 'data:image/png;base64,AAAA', pages: 1 });
  await flushPromises();
  expect(w.text()).toContain('new response');
  expect(w.find('img').exists()).toBe(false);
  w.unmount();
});
it('sends only an opaque save grant with the answer id', async () => {
  const send = vi.spyOn(bridge, 'call').mockResolvedValueOnce({ grant: 'destination' }).mockResolvedValueOnce(true);
  const w = mount(AnswerViewer, { props: { response: { ...reply, more: false }, environment: 'local', tab: 'Body' } });
  await w.get('button.download').trigger('click');
  expect(w.get('[role="dialog"]').text()).toContain('passwords');
  await w.get('button[autofocus]').trigger('click');
  expect(send).not.toHaveBeenCalled();
  await w.get('button.download').trigger('click');
  await w.get('button.danger').trigger('click');
  await flushPromises();
  expect(send).toHaveBeenNthCalledWith(1, 'pickSave', { name: 'answer.txt' });
  expect(send).toHaveBeenNthCalledWith(2, 'apiStudio', { ask: { act: 'download', id: 'a', grant: 'destination' } });
  expect(w.text()).toContain('Answer saved');
  w.unmount();
});

it('loads recent metadata without request references and clears it only when confirmed', async () => {
  const { default: ApiHistory } = await import('@/components/devtools/api/ApiHistory.vue');
  const reply = {
    enabled: true,
    saved: true,
    entries: [
      {
        local: true,
        method: 'POST',
        at: 1700000000000,
        elapsed: 38,
        bytes: 1024,
        status: 201,
        body: 'hidden-body',
        address: 'hidden-address',
        project: 'hidden-name',
      },
    ],
  };
  const send = vi
    .spyOn(bridge, 'call')
    .mockResolvedValueOnce(reply)
    .mockResolvedValueOnce(true)
    .mockResolvedValueOnce({ ...reply, entries: [] });
  const w = mount(ApiHistory);
  await flushPromises();
  expect(send).toHaveBeenCalledWith('apiStudio', { ask: { act: 'history' } });
  expect(w.text()).toContain('POST');
  expect(w.text()).toContain('This computer');
  expect(w.text()).toContain('201');
  expect(w.text()).not.toContain('hidden-');
  await w.get('button[aria-label="Clear history"]').trigger('click');
  expect(send).toHaveBeenCalledTimes(1);
  await w.get('button[aria-label="Clear API history"]').trigger('click');
  await flushPromises();
  expect(send).toHaveBeenNthCalledWith(2, 'apiStudio', { ask: { act: 'clearHistory' } });
  expect(w.text()).toContain('No requests');
  w.unmount();
});
it('distinguishes interrupted writes from incomplete HTTP replies without inventing missing measurements', async () => {
  const { default: ApiHistory } = await import('@/components/devtools/api/ApiHistory.vue');
  const row = { method: 'POST', at: 1700000000000, local: true, elapsed: null, bytes: null, status: null };
  vi.spyOn(bridge, 'call').mockResolvedValueOnce({
    enabled: true,
    saved: true,
    entries: [
      { ...row, outcome: 'uncertain' },
      { ...row, outcome: 'incomplete', status: 201 },
    ],
  });
  const w = mount(ApiHistory);
  await flushPromises();
  expect(w.text()).toContain('May have been applied');
  expect(w.text()).not.toMatch(/0 ms|0 B|NaN|undefined/);
  await w.get('[aria-label="Search history"]').setValue('incomplete');
  const found = w.findAll('button.branch');
  expect(found).toHaveLength(1);
  await found[0]!.trigger('click');
  expect(w.get('.details').text()).toContain('201');
  expect(w.get('.details').text()).toContain('incomplete body');
  w.unmount();
});
it('explains how to restore history when recent items are disabled', async () => {
  const { default: ApiHistory } = await import('@/components/devtools/api/ApiHistory.vue');
  vi.spyOn(bridge, 'call').mockResolvedValueOnce({ enabled: false, saved: true, entries: [] });
  const w = mount(ApiHistory);
  await flushPromises();
  expect(w.text()).toContain('History is off');
  expect(w.text()).toContain('Settings');
  expect(w.find('[aria-label="Clear history"]').exists()).toBe(false);
  w.unmount();
});
