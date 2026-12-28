import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
import { mount } from '@vue/test-utils';
import StudioScene from '@/components/work/StudioScene.vue';

const readSource = (rel: string) => readFileSync(resolve(__dirname, '..', rel), 'utf8');
const styleBlock = (src: string) => src.match(/<style[^>]*>([\s\S]*?)<\/style>/)?.[1] ?? '';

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
    expect(w.classes()).toContain('studio-scene');
    expect(w.classes()).toContain('studio-scene-' + kind);
    expect(w.get('h1').text()).toContain(kind === 'notes' ? 'Notes' : 'Studio');
    const buttons = w.findAll('button');
    expect(buttons.map((b) => b.text())).toEqual(['Open', 'Create', 'More']);
    for (const [i, button] of buttons.entries()) {
      await button.trigger('click');
      expect(actions[i]!.run).toHaveBeenCalledOnce();
    }
    w.unmount();
  });

  it('uses collision-free CSS selectors across all four studio scenes and NotesView', () => {
    const sceneCss = styleBlock(readSource('src/components/work/StudioScene.vue'));
    const notesCss = styleBlock(readSource('src/views/NotesView.vue'));
    const sheetCss = styleBlock(readSource('src/views/SpreadsheetStudio.vue'));
    const docCss = styleBlock(readSource('src/views/DocumentStudio.vue'));
    const apiCss = ['ApiStudio', 'ApiWorkspace']
      .map((name) => styleBlock(readSource('src/components/devtools/api/' + name + '.vue')))
      .join('\n');

    for (const kind of ['sheet', 'document', 'notes', 'api']) {
      expect(sceneCss).toContain('.studio-scene-' + kind);
      expect(sceneCss).not.toMatch(new RegExp(`\\.${kind}(?![a-zA-Z0-9_-])`));
    }
    expect(sceneCss).not.toMatch(/\.scene(?![a-zA-Z0-9_-])/);
    expect(sceneCss).not.toMatch(/--(?:lit|shade|night)\b/);

    expect(notesCss).not.toMatch(/\.notes(?![a-zA-Z0-9_-])/);
    expect(notesCss).toContain('.notes-workspace');
    expect(sheetCss).not.toMatch(/\.sheet(?![a-zA-Z0-9_-])/);
    expect(docCss).not.toMatch(/\.document(?![a-zA-Z0-9_-])/);
    expect(apiCss).not.toMatch(/\.api(?![a-zA-Z0-9_-])/);
  });
});
