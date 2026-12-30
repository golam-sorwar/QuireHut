import { mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import { AppError } from '@/lib/bridge';
import * as tools from '@/lib/devtools';
import JsonStudio from '@/components/studio/JsonStudio.vue';

afterEach(() => vi.restoreAllMocks());

it('refuses a tree rename to a decoded sibling name, even when filtered, and keeps the draft for correction', async () => {
  const w = mount(JsonStudio, { props: { initial: 'structured' } });
  const input = w.get('#u01-input');
  const source = String.raw`{"outer":{"old" : 1e400,"\u0061":-0},"new":0,"new":1}`;
  await input.setValue(source);
  const click = (label: string) =>
    w
      .findAll('button')
      .find((b) => b.text() === label)!
      .trigger('click');
  await click('Tree');
  await w.get('[aria-label="Search keys and values"]').setValue('old');
  await w.get('.twig button[aria-pressed]').trigger('click');
  await click('Edit');
  await w.get('[aria-label="Property name"]').setValue('a');
  await click('Apply edit');
  expect(w.get('[role="alert"]').text()).toContain('already');
  expect((input.element as HTMLTextAreaElement).value).toBe(source);
  expect((w.get('[aria-label="JSON value"]').element as HTMLTextAreaElement).value).toBe('1e400');
  await w.get('[aria-label="Property name"]').setValue('new');
  await click('Apply edit');
  expect((input.element as HTMLTextAreaElement).value).toBe(source.replace('old', 'new'));
  w.unmount();
});

it('shows the worker refusal instead of its error code and leaves no previous conversion to copy or save', async () => {
  const convert = vi.spyOn(tools, 'invokeDevTool');
  const detail = 'Line 2, column 1: Repeated YAML key. Use a unique name.';
  convert.mockResolvedValueOnce({ output: '{"n":1.20e+03}', warnings: [] });
  convert.mockRejectedValueOnce(new AppError({ code: 'invalidRequest', detail }));
  const w = mount(JsonStudio, { props: { initial: 'structured' } });
  await w
    .findAll('button')
    .find((b) => b.text() === 'Convert')!
    .trigger('click');
  await w.get('[title="Reverse conversion"]').trigger('click');
  await w.get('#u01-input').setValue('n: 1.20e+03');
  await vi.waitFor(() => expect((w.get('#studio-result').element as HTMLTextAreaElement).value).toContain('1.20e+03'));
  await w.get('#u01-input').setValue('n: 1\nn: 2');
  await vi.waitFor(() => expect(w.get('[role="alert"]').text()).toContain(detail));
  expect(w.find('#studio-result').exists()).toBe(false);
  expect(w.get('[data-testid="copy-output-btn"]').attributes('disabled')).toBeDefined();
  expect(w.get('[data-testid="save-output-btn"]').attributes('disabled')).toBeDefined();
  w.unmount();
});
