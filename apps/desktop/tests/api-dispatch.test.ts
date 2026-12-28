import { afterEach, expect, it, vi } from 'vitest';
import { mount, flushPromises } from '@vue/test-utils';
import * as bridge from '@/lib/bridge';
import * as dispatch from '@/components/devtools/api/dispatch';
import ApiStudio from '@/components/devtools/api/ApiWorkspace.vue';
import type { ApiProject } from '@/bindings/ApiProject';
const marker = 'only-during-the-test';
afterEach(() => {
  dispatch.enabled.value = false;
  vi.restoreAllMocks();
});
const reply = { status: 200, body: '{}', headers: [] as [string, string][], elapsed: 2, bytes: 2 };
function setup() {
  const saved: ApiProject[] = [];
  vi.spyOn(bridge, 'call').mockImplementation((async (name: string, args: any) => {
    if (name === 'pickSave') return { grant: 'out' };
    if (args.ask?.act === 'save') saved.push(args.ask.project);
    return null;
  }) as typeof bridge.call);
  const send = vi.spyOn(dispatch, 'sendApi').mockResolvedValue(reply);
  const w = mount(ApiStudio, { attachTo: document.body });
  const press = async (label: string) => {
    const b = w.findAll('button').find((b) => b.text().trim() === label || b.attributes('aria-label') === label);
    expect(b, label).toBeDefined();
    await b!.trigger('click');
    await flushPromises();
  };
  const get = (name: string) => w.get('[aria-label="' + name + '"]');
  return { w, get, press, saved, send };
}
it('sets secret folder login once and hands the same isolated environment to the next protected send', async () => {
  const { w, get, press, saved, send } = setup();
  try {
    await press('Notes');
    await get('Folder path').setValue('Root / Child');
    await press('Sign-in');
    await get('Apply sign-in to').setValue('1');
    await get('Sign-in method').setValue('bearer');
    await get('Secret variable').setValue('personal');
    await get('Sign-in secret').setValue(marker);
    await press('Apply sign-in');
    await press('Send request');
    await press('New request');
    await press('Environments');
    await get('Protected environment').setValue(true);
    await press('Send request');
    expect(send).toHaveBeenCalledTimes(2);
    expect(send.mock.calls[0]![3]).toBe(send.mock.calls[1]![3]);
    expect(send.mock.calls[1]![4]?.protected).toBe(true);
    expect(send.mock.calls[1]![0].headers[0]).toMatchObject({ name: 'Authorization', value: 'Bearer ' + marker });
    await press('Save project');
    expect(saved[0]?.groups?.[0]).toMatchObject({ path: ['Root'], signIn: { slot: 'personal', kind: 'bearer' } });
    expect(JSON.stringify(saved[0])).not.toContain(marker);
    expect(w.text()).not.toContain(marker);
    await press('Add environment');
    expect((get('Address').element as HTMLInputElement).value).toContain('127.0.0.1');
    expect(w.text()).toContain('Enter personal');
  } finally {
    w.unmount();
  }
});
it('previews the target without sending and cancels an active request by operation id', async () => {
  const { w, get, press, send } = setup();
  let done: (v: typeof reply) => void = () => {};
  const pending = new Promise<typeof reply>((resolve) => {
    done = resolve;
  });
  const cancel = vi.spyOn(dispatch, 'cancelApi').mockResolvedValue(undefined);
  send.mockReturnValue(pending);
  try {
    await get('Address').setValue('http://api.example.test/books');
    // Until a person allows it, nothing goes there. The last line says so instead of naming it as the destination.
    expect(w.text()).toContain('This computer only · api.example.test is not allowed');
    expect(w.text()).not.toContain('Sends to');
    dispatch.enabled.value = true;
    await flushPromises();
    expect(w.text()).toContain('Sends to api.example.test');
    expect(w.text()).toContain('Not encrypted');
    expect(send).not.toHaveBeenCalled();
    await get('Address').setValue('http://localhost:5000/books');
    await press('Send request');
    await press('Cancel request');
    expect(cancel).toHaveBeenCalledWith(send.mock.calls[0]![2]);
    done(reply);
    await flushPromises();
  } finally {
    w.unmount();
  }
});
it('switching from JSON to a form protects the old body and keeps file handles out of project files', async () => {
  const { w, get, press, saved } = setup();
  try {
    await press('Body');
    await get('Body type').setValue('json');
    await get('Request body').setValue('{"name":"Sky"}');
    await get('Body type').setValue('form');
    expect(w.text()).toContain('Change body type');
    await press('Keep body');
    expect((get('Request body').element as HTMLTextAreaElement).value).toContain('Sky');
    await get('Body type').setValue('form');
    await press('Change body');
    await press('Add field');
    await get('Field 1 name').setValue('student');
    await get('Field 1 value').setValue('Sky');
    await press('Save project');
    expect(saved[0]?.requests[0]?.body).toBe('');
    expect(saved[0]?.requests[0]?.fields?.[0]).toMatchObject({ name: 'student', value: 'Sky' });
  } finally {
    w.unmount();
  }
});

it('keeps the original send target visible while the user changes requests', async () => {
  const { w, get, press, send } = setup();
  let done: (v: typeof reply) => void = () => {};
  send.mockReturnValue(
    new Promise<typeof reply>((resolve) => {
      done = resolve;
    }),
  );
  try {
    dispatch.enabled.value = true;
    await get('Address').setValue('https://api.example.test/items');
    await press('Send request');
    await press('New request');
    expect(w.text()).toContain('Sends to api.example.test');
    done(reply);
    await flushPromises();
    expect(w.text()).toContain('Sends to this computer · Other servers allowed');
  } finally {
    w.unmount();
  }
});

it('passes OAuth client configuration separately from the ephemeral secret and never injects tokens on the page', async () => {
  vi.spyOn(bridge, 'native', 'get').mockReturnValue(true);
  vi.spyOn(dispatch, 'configure').mockResolvedValue(undefined);
  const authorize = vi.spyOn(dispatch, 'signIn').mockResolvedValue(undefined);
  const { w, get, press, send, saved } = setup();
  try {
    await press('Sign-in');
    await get('Sign-in method').setValue('client');
    await get('Client ID').setValue('demo');
    await get('Token URL').setValue('http://127.0.0.1:8123/token');
    await get('Sign-in secret').setValue(marker);
    expect(authorize).not.toHaveBeenCalled();
    await press('Sign in');
    expect(authorize).toHaveBeenCalledWith(
      expect.objectContaining({ kind: 'client', clientId: 'demo' }),
      marker,
      expect.any(String),
      'http://127.0.0.1:8080/',
    );
    await press('Send request');
    expect(send.mock.calls[0]![0].signIn?.kind).toBe('client');
    expect(send.mock.calls[0]![0].headers).toHaveLength(0);
    expect(JSON.stringify(send.mock.calls)).not.toContain(marker);
    await press('Save project');
    expect(JSON.stringify(saved)).not.toContain(marker);
  } finally {
    w.unmount();
  }
});

import SendRequest from '@/components/devtools/api/SendRequest.vue';
it('lists every redirect under Time without displaying a misleading list for direct responses', async () => {
  const redirected = { ...reply, redirects: ['One', 'Two · Not encrypted'] };
  const w = mount(SendRequest, {
    props: { response: redirected, environment: 'local', previous: null, busy: false, problem: '', curl: '', checks: [] },
  });
  try {
    await w
      .findAll('button')
      .find((b) => b.text().trim() === 'Time')!
      .trigger('click');
    expect(
      w
        .get('ol')
        .findAll('li')
        .map((item) => item.text()),
    ).toEqual(redirected.redirects);
    await w.setProps({ response: reply });
    await w
      .findAll('button')
      .find((b) => b.text().trim() === 'Time')!
      .trigger('click');
    expect(w.find('ol').exists()).toBe(false);
  } finally {
    w.unmount();
  }
});
it('makes a mock route from the original sent template without copying the resolved address or request headers', async () => {
  const { w, get, press, saved, send } = setup();
  try {
    send.mockResolvedValue({ ...reply, body: '{"name":"Sky"}' });
    await get('Address').setValue('http://127.0.0.1:8080/students/{{student}}');
    await press('Environments');
    await press('Add variable');
    await get('Variable 1 name').setValue('student');
    await get('Variable 1 value').setValue('77');
    await press('Send request');
    await get('Address').setValue('http://127.0.0.1:8080/other');
    await press('Data');
    await press('Create mock route');
    await press('Save project');
    expect(saved[0]?.routes).toEqual([
      expect.objectContaining({ path: '/students/:student', body: '{"name":"Sky"}', headers: [] }),
    ]);
  } finally {
    w.unmount();
  }
});
it('opens Live without connecting and prepares a webhook replay for an explicit Send', async () => {
  vi.spyOn(bridge, 'native', 'get').mockReturnValue(true);
  vi.spyOn(dispatch, 'configure').mockResolvedValue(undefined);
  const { w, get, press, send } = setup();
  try {
    await press('Live');
    await press('Webhook inbox');
    expect(w.find('[aria-label="Inbox answer"]').exists()).toBe(true);
    expect(send).not.toHaveBeenCalled();
    await w.getComponent({ name: 'Live' }).vm.$emit('replay', {
      method: 'POST',
      address: 'http://127.0.0.1:8080/inbox',
      headers: [],
      query: [],
      name: 'Webhook',
      format: 'json',
      body: '{}',
    });
    await flushPromises();
    expect((get('Address').element as HTMLInputElement).value).toContain('/inbox');
    expect(send).not.toHaveBeenCalled();
  } finally {
    w.unmount();
  }
});
