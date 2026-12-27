import { describe, it, expect, vi } from 'vitest';
import { mount } from '@vue/test-utils';
import StudioScene from '@/components/work/StudioScene.vue';
describe('Studio start views', () => {
  it.each([
    ['sheet', "See what's in your sheet"],
    ['document', 'Read or write anything'],
    ['notes', "What's on your mind?"],
    ['api', "Test it before it's built"],
  ] as const)('gives %s a named scene and working keyboard buttons', async (kind, title) => {
    const actions = ['Open', 'Create', 'More'].map((label) => ({ label, run: vi.fn() }));
    const w = mount(StudioScene, { props: { kind, actions } });
    expect(w.get('h2').text()).toBe(title);
    expect(w.findAll('svg.art')).toHaveLength(1);
    expect(w.get('h1').text()).toContain(kind === 'notes' ? 'Notes' : 'Studio');
    const buttons = w.findAll('button');
    expect(buttons.map((b) => b.text())).toEqual(['Open', 'Create', 'More']);
    for (const [i, button] of buttons.entries()) {
      await button.trigger('click');
      expect(actions[i]!.run).toHaveBeenCalledOnce();
    }
    w.unmount();
  });
});
