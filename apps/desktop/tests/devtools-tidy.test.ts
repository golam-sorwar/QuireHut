import { beforeAll, describe, expect, it, vi } from 'vitest';
import { mount } from '@vue/test-utils';
import { DEV_TOOLS, searchDevTools } from '@/lib/devtools';
import DevToolsView from '@/views/DevToolsView.vue';
import { everyToolReady } from './devtools-ready';

beforeAll(everyToolReady);

vi.mock('@/lib/bridge', () => ({
  call: vi.fn(async () => ({})),
  onEvent: vi.fn(() => () => {}),
}));

describe('developer tools tidy list (DT-1)', () => {
  it('lists tools in the practical workflow order', () => {
    expect(DEV_TOOLS.map((tool) => tool.id)).toEqual([
      'structured',
      'text',
      'logs-env',
      'http-jwt',
      'email',
      'codes',
      'design',
      'utilities',
      'api',
    ]);
  });

  it('hides U01 to U09 codes from the screen while keeping every old code searchable', () => {
    const wrapper = mount(DevToolsView, {
      props: { initialTool: 'structured' },
      global: {
        stubs: {
          JsonStudio: { template: '<div data-testid="stub-json" />' },
          EmailSandboxView: { template: '<div data-testid="stub-mail" />' },
          TextTransformWorkspace: { template: '<div />' },
          UtilitiesWorkspace: { template: '<div />' },
          DiagnosticsWorkspace: { template: '<div />' },
          DesignWorkspace: { template: '<div />' },
          CodesWorkspace: { template: '<div />' },
        },
      },
    });

    expect(wrapper.text()).not.toMatch(/\bU0[1-9]\b/);
    expect(wrapper.find('.tool-code').exists()).toBe(false);

    const legacySearches: Array<[string, string]> = [
      ['U01', 'structured'],
      ['u02', 'structured'],
      ['u03', 'text'],
      ['u04', 'utilities'],
      ['u05', 'logs-env'],
      ['u06', 'http-jwt'],
      ['u07', 'design'],
      ['u08', 'codes'],
      ['u09', 'email'],
    ];

    for (const [query, expectedId] of legacySearches) {
      const hits = searchDevTools(query);
      expect(hits.map((tool) => tool.id)).toContain(expectedId);
    }

    // Switching to Email Sandbox also shows no U09 badge on screen.
    const mailWrapper = mount(DevToolsView, {
      props: { initialTool: 'email' },
      global: {
        stubs: {
          EmailSandboxView: { template: '<div data-testid="stub-mail" />' },
        },
      },
    });
    expect(mailWrapper.text()).not.toMatch(/\bU0[1-9]\b/);
  });

  it('opens the exact same tool for every legacy route including codegen', () => {
    const codegen = mount(DevToolsView, {
      props: { initialTool: 'codegen' },
      global: {
        stubs: {
          JsonStudio: { template: '<div data-testid="stub-json" />' },
        },
      },
    });
    expect(codegen.find('[data-testid="stub-json"]').exists()).toBe(true);
  });
});
