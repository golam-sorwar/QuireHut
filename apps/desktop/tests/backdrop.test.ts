import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { shallowMount } from '@vue/test-utils';
import { compileStyle, parse } from 'vue/compiler-sfc';
import { describe, expect, it } from 'vitest';
import App from '@/App.vue';
import AmbientBackdrop from '@/components/AmbientBackdrop.vue';
import { activeId, tabs } from '@/lib/store';

const file = resolve(__dirname, '../src/components/AmbientBackdrop.vue');
const source = parse(readFileSync(file, 'utf8')).descriptor.styles[0]!.content;
const css = compileStyle({ source, filename: file, id: 'data-v-test', scoped: true }).code.replace(/\/\*[\s\S]*?\*\//g, '');
const selectors = [...css.matchAll(/([^{}]+)\{/g)].map((m) => m[1]!.trim());

describe('the shapes behind the pages', () => {
  it('never styles the page itself', () => {
    // A rule on the root element alone would hide or change the whole application.
    expect(selectors.filter((s) => /^:root(\[[^\]]*\]|:not\([^)]*\))*$/.test(s))).toEqual([]);
    expect(css).toMatch(/:root\[data-theme='contrast'\] \.ambient\s*\{\s*display: none/);
  });
  it('holds still unless more movement was asked for', () => {
    expect(css).toMatch(/:root:not\(\[data-motion='full'\]\) \.ambient \*\s*\{\s*animation: none !important/);
  });
  it('draws only on Home and empty screens, not behind open documents', async () => {
    tabs.splice(1);
    activeId.value = 'home';
    const w = shallowMount(App);
    try {
      expect(w.findComponent(AmbientBackdrop).exists()).toBe(true);
      tabs.push({
        id: 'doc-1',
        kind: 'document',
        title: 'a.pdf',
        mode: 'view',
        file: { handle: 'h1', name: 'a.pdf', bytes: 10, revision: '1', info: null, error: null },
        session: {
          session: 's1',
          name: 'a.pdf',
          bytes: 10,
          info: { type: 'pdf', pages: [] } as never,
          version: 1,
          dirty: false,
          samePages: true,
          warnings: [],
          undo: null,
          redo: null,
        },
      });
      activeId.value = 'doc-1';
      await w.vm.$nextTick();
      expect(w.findComponent(AmbientBackdrop).exists()).toBe(false);
    } finally {
      w.unmount();
      tabs.splice(1);
      activeId.value = 'home';
    }
  });
});
