import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import type { FfError } from '@/bindings/FfError';
import ApiStudio from '@/components/devtools/api/ApiWorkspace.vue';
import { blankProject, projectProblem } from '@/components/devtools/api/request';
import * as bridge from '@/lib/bridge';

afterEach(() => vi.restoreAllMocks());
it('says which line or field of a project file is wrong', async () => {
  const w = mount(ApiStudio);
  const project = blankProject();
  const opened = vi.spyOn(bridge, 'call');
  const open = async (answer: () => unknown) => {
    opened.mockImplementation((async (name: string, input: { ask?: { act: string } }) => {
      if (name === 'pickFiles') return [{ name: 'Orders.json', handle: 'a' }];
      return input?.ask?.act === 'open' ? answer() : {};
    }) as never);
    await w
      .findAll('button')
      .find((b) => b.text().trim() === 'Open project')!
      .trigger('click');
    await flushPromises();
    return w.get('[role="alert"]').text();
  };
  const refuse = (info: FfError) => () => {
    throw new bridge.AppError(info);
  };
  expect(await open(refuse({ code: 'invalidRequest', detail: 'In request 1, “address” is missing. Look at line 4.' }))).toContain(
    'Could not open this project. In request 1, “address” is missing. Look at line 4.',
  );
  expect(await open(refuse({ code: 'io', detail: '/home/someone' }))).toContain('Check the file and try again.');
  project.requests.push({ ...project.requests[0]!, headers: [{ kind: 'plain', name: 'Cookie', value: 'synthetic-only' }] });
  const text = await open(() => project);
  expect(text).toContain('Look at request 2, headers.');
  expect(text).not.toContain('synthetic-only');
  w.unmount();
});
it('names the place of a secret before a project is saved', () => {
  const project = blankProject();
  expect(projectProblem(project)).toBe('');
  project.environments.push({ name: 'Two', variables: [{ kind: 'plain', name: 'token', value: 'synthetic-only' }] });
  expect(projectProblem(project)).toBe('Move passwords and tokens into a secret variable before saving. Look at environment 2.');
  project.environments.pop();
  project.checks = [[{ kind: 'equals', field: 'password', value: 'synthetic-only' }]];
  expect(projectProblem(project)).toBe('Remove secret values from names, folders and checks. Look at request 1.');
});
