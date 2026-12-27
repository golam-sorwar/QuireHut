import { enableAutoUnmount, mount, flushPromises } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import type { CarePlan } from '@/bindings/CarePlan';
import ExtraProject from '@/components/system-care/cleanup/ExtraProject.vue';
import ExtraSources from '@/components/system-care/cleanup/ExtraSources.vue';
import type { SystemCareContext } from '@/lib/system-care/contract';

const { call, add, open } = vi.hoisted(() => ({ call: vi.fn(), add: vi.fn(), open: vi.fn() }));
vi.mock('@/lib/bridge', () => ({ call }));
vi.mock('@/lib/system-care/sharedPlan', () => ({
  useCarePlan: () => ({
    groups: { value: [{ kind: 'cleanup', key: 'one', name: 'Cursor · compiled scripts', bytes: 42 }] },
    add,
    review: open,
  }),
}));
enableAutoUnmount(afterEach);
afterEach(() => {
  vi.resetAllMocks();
});
const context: SystemCareContext = {
  tabId: 'desk',
  visible: true,
  revision: 1,
  busy: false,
  error: '',
  snapshot: null,
  folder: { name: 'Garden', grant: 'private-grant' },
};
const sources = ['Python · compiled modules', 'Rust · incremental builds'];
const preview: CarePlan = {
  plan: 'private-plan',
  limited: false,
  skipped: 2,
  sources: sources.map((name) => ({ name, count: 1, status: 'Checked' })),
  items: sources.map((source, i) => ({
    source,
    name: 'Generated ' + i,
    id: 'opaque-' + i,
    bytes: 700,
    modified: 12345,
    keeper: null,
  })),
};

it('requires a separate check, no initial ticks and explicit handoff of the chosen IDs only', async () => {
  call.mockResolvedValue(preview);
  add.mockReturnValue(true);
  const review = mount(ExtraProject, { props: { context } });
  expect(call).not.toHaveBeenCalled();
  await review.get('[data-testid=sc-project-check]').trigger('click');
  await flushPromises();
  expect(call).toHaveBeenCalledExactlyOnceWith('careProjectCaches', { id: expect.any(String), grant: 'private-grant' });
  expect(review.get('[data-testid=sc-project-add]').attributes('disabled')).toBeDefined();
  expect(review.text()).not.toContain('private-');
  expect(review.text()).toContain('2 items skipped');
  await review.findAll('input')[1]!.setValue(true);
  await review.get('[data-testid=sc-project-add]').trigger('click');
  expect(add).toHaveBeenCalledExactlyOnceWith('project', preview, ['opaque-1']);
  expect(open).toHaveBeenCalledTimes(1);
  await review.setProps({ context: { ...context, revision: 2 } });
  expect(call).toHaveBeenCalledTimes(1);
});

it('cancels a stale grant and dismisses even a late reply', async () => {
  let finish!: (value: CarePlan) => void;
  call
    .mockImplementationOnce(
      () =>
        new Promise<CarePlan>((resolve) => {
          finish = resolve;
        }),
    )
    .mockResolvedValue(null);
  const review = mount(ExtraProject, { props: { context } });
  await review.get('[data-testid=sc-project-check]').trigger('click');
  await review.setProps({ context: { ...context, folder: null } });
  expect(call).toHaveBeenLastCalledWith('cancelSystemCare', { id: call.mock.calls[0]![1].id });
  finish(preview);
  await flushPromises();
  expect(call).toHaveBeenLastCalledWith('careDismiss', { plan: 'private-plan' });
  expect(review.find('input').exists()).toBe(false);
  expect(add).not.toHaveBeenCalled();
});

it('keeps a failed handoff in this room and releases it on scope change', async () => {
  call.mockResolvedValue(preview);
  add.mockReturnValue(false);
  const review = mount(ExtraProject, { props: { context } });
  await review.get('[data-testid=sc-project-check]').trigger('click');
  await flushPromises();
  await review.get('input').setValue(true);
  await review.get('[data-testid=sc-project-add]').trigger('click');
  expect(open).not.toHaveBeenCalled();
  expect(review.text()).toContain('protected items');
  await review.setProps({ context: { ...context, revision: 2 } });
  expect(call).toHaveBeenLastCalledWith('careDismiss', { plan: 'private-plan' });
  expect(review.find('input').exists()).toBe(false);
});

it('shows verified AI editor scripts apart from app-owned models without selecting them', async () => {
  const panel = mount(ExtraSources, { props: { context } });
  const ai = panel.get('[data-testid=sc-ai-editors]');
  expect(ai.text()).toContain('Cursor · compiled scripts');
  expect(ai.text()).toContain('42 B');
  await ai.get('button').trigger('click');
  expect(open).toHaveBeenCalledTimes(1);
  expect(add).not.toHaveBeenCalled();
  expect(call).not.toHaveBeenCalled();
});
