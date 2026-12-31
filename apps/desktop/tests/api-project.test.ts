import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import * as bridge from '@/lib/bridge';
import { blankProject, serializable } from '@/components/devtools/api/request';
import ApiStudio from '@/components/devtools/api/ApiStudio.vue';
afterEach(() => vi.restoreAllMocks());

it('round trips the folders, steps, protected environments and request options', () => {
  const project = blankProject();
  Object.assign(project, { format: 3, folders: [['Visits']], checks: [[{ kind: 'status', field: '', value: '404' }]] });
  Object.assign(project.environments[0]!, { protected: true });
  Object.assign(project.requests[0]!, {
    description: 'Create',
    checks: [{ kind: 'capture', field: 'id', value: 'student' }],
    format: 'graphql',
    variables: '{}',
    timeout: 23,
    fields: [{ kind: 'secret', name: 'token' }],
  });
  expect(serializable(project)).toEqual(project);
});

it('uses the first destination again and offers a copy if an outside edit intervenes', async () => {
  const actions: string[] = [];
  vi.spyOn(bridge, 'call').mockImplementation((async (name: string, args: any) => {
    if (name === 'pickSave') {
      actions.push(name);
      return { grant: 'file' };
    }
    if (name === 'apiStudio') {
      const { act, handle, project } = args.ask;
      if (act === 'save') {
        actions.push('save ' + project.format);
        return { handle: 'chosen' };
      }
      if (act === 'update') {
        actions.push('update ' + handle);
        return { changed: true };
      }
    }
    return null;
  }) as typeof bridge.call);
  const w = mount(ApiStudio, { props: { recoverable: true }, attachTo: document.body });
  try {
    const save = async () => {
      await w.get('[aria-label="Save project"]').trigger('click');
      await flushPromises();
    };
    await flushPromises();
    expect(w.get('.scene.api').text()).toContain("Test it before it's built");
    await w.get('.scene.api .cta').trigger('click');
    await vi.waitFor(() => w.get('[aria-label="Project name"]'), 5000);
    await w.get('[aria-label="Project name"]').setValue('First');
    await save();
    await w.get('[aria-label="Project name"]').setValue('Second');
    await save();
    expect(actions).toEqual(['pickSave', 'save 3', 'update chosen']);
    expect(document.body.textContent).toContain('Save a copy');
    expect(w.emitted('dirty')?.at(-1)).toEqual([true]);
  } finally {
    w.unmount();
  }
});

it('offers a safe recovery after restart and leaves the recovered project unsaved', async () => {
  const saved = blankProject();
  saved.name = 'Campus';
  vi.spyOn(bridge, 'call').mockImplementation((async (name: string, args: any) =>
    name === 'apiStudio' && args.ask.act === 'recover' ? saved : null) as typeof bridge.call);
  const w = mount(ApiStudio, { props: { recoverable: true }, attachTo: document.body });
  try {
    await vi.waitFor(() => w.get('.api-studio .actions'), 5000);
    const restore = Array.from(document.querySelectorAll('button')).find((b) => b.textContent?.trim() === 'Recover project');
    expect(restore).toBeDefined();
    restore!.click();
    await flushPromises();
    expect(w.get<HTMLInputElement>('[aria-label="Project name"]').element.value).toBe('Campus');
    expect(w.emitted('dirty')?.at(-1)).toEqual([true]);
  } finally {
    w.unmount();
  }
});
