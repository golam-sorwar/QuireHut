import { describe, expect, it, vi } from 'vitest';
import { mount } from '@vue/test-utils';
import { gzipSync, gunzipSync, inflateSync } from 'node:zlib';
import TextTransformWorkspace from '@/components/devtools/TextTransformWorkspace.vue';
import { parseSafePreset, serializeSafePreset, stepLabelFor, type PipelineStepKind } from '@/lib/devtools/textTransforms';
import { processPipeline } from '@/lib/devtools/pipeline';

const steps = (...kinds: PipelineStepKind[]) =>
  kinds.map((kind, i) => ({ id: String(i), kind, label: stepLabelFor(kind), enabled: true }));

describe('Text pipeline', () => {
  it('keeps bytes exact through compression, previews, and hex transport', async () => {
    const bytes = '00ff1020';
    for (const [kind, decompress] of [
      ['gzip', gunzipSync],
      ['deflate', inflateSync],
    ] as const) {
      const run = await processPipeline(bytes, steps('hex-decode', kind, 'hex-encode'));
      expect(run.ok).toBe(true);
      expect(run.steps[0]?.preview).toBe(bytes);
      expect(run.steps[0]?.outputBytes).toBe(4);
      expect(decompress(Buffer.from(run.output, 'hex')).toString('hex')).toBe(bytes);
    }
    const round = await processPipeline('café', steps('gzip', 'gunzip', 'utf8-decode', 'url-encode'));
    expect(round.output).toBe('caf%C3%A9');
  });

  it('checks standard digest and HMAC vectors and never serializes a key', async () => {
    const digest = await processPipeline('abc', steps('sha256'));
    expect(digest.output).toBe('ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad');
    const hmac = steps('hmac-sha256');
    const signature = await processPipeline('The quick brown fox jumps over the lazy dog', hmac, 'key');
    expect(signature.output).toBe('f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8');
    expect((await processPipeline('abc', hmac)).ok).toBe(false);
    const parsed = parseSafePreset('{"version":1,"steps":[{"kind":"hmac-sha256","options":{"key":"do-not-store"}}]}');
    expect(parsed.ok).toBe(true);
    if (parsed.ok) {
      expect(JSON.stringify(parsed.steps)).not.toContain('do-not-store');
      expect(serializeSafePreset('Signature', parsed.steps)).not.toContain('do-not-store');
    }
  });

  it('stops on malformed bytes, bad UTF-8 and excessive expansion without exporting partial text', async () => {
    expect((await processPipeline('a', steps('hex-decode'))).ok).toBe(false);
    expect((await processPipeline('ff', steps('hex-decode', 'utf8-decode'))).failedStepIndex).toBe(1);
    const bomb = gzipSync('x'.repeat(2 * 1024 * 1024 + 1)).toString('hex');
    const result = await processPipeline(bomb, steps('hex-decode', 'gunzip', 'sha256'));
    expect(result.error).toMatch(/2 MiB/);
    expect(result.steps).toHaveLength(2);
    expect(result.output).toBe('');
  });

  it('terminates a cancelled pipeline and ignores late worker results', async () => {
    const terminate = vi.fn();
    let reply: ((event: { data: { output: string; ok: boolean } }) => void) | undefined;
    vi.stubGlobal(
      'Worker',
      class {
        terminate = terminate;
        set onmessage(callback: typeof reply) {
          reply = callback;
        }
        postMessage() {}
      },
    );
    const w = mount(TextTransformWorkspace, { props: { activeMode: 'transform' } });
    try {
      await w.get('#u03-input').setValue('example');
      await w.get('#u03-mode').setValue('pipeline');
      await w.get('[aria-label="Preset library"]').setValue('Gzip to hex');
      expect(w.findAll('.pipeline-list input')).toHaveLength(2);
      await w
        .findAll('button')
        .find((b) => b.text() === 'Cancel')!
        .trigger('click');
      expect(terminate).toHaveBeenCalled();
      reply?.({ data: { ok: true, output: 'obsolete' } });
      await w.vm.$nextTick();
      expect(w.text()).not.toContain('obsolete');
      expect(w.get('[data-testid="copy-output-btn"]').attributes('disabled')).toBeDefined();
    } finally {
      w.unmount();
      vi.unstubAllGlobals();
    }
  });

  it('only suggests a transform on explicit clipboard inspection and leaves the draft alone', async () => {
    const readText = vi.spyOn(navigator.clipboard, 'readText').mockResolvedValue('1f8b08000000');
    const w = mount(TextTransformWorkspace, { props: { activeMode: 'transform' } });
    try {
      await w.get('#u03-input').setValue('my draft');
      await w.get('#u03-mode').setValue('pipeline');
      expect(readText).not.toHaveBeenCalled();
      await w.get('[data-testid="suggest-clipboard"]').trigger('click');
      expect(readText).toHaveBeenCalledOnce();
      expect(w.get('[data-testid="devtools-status"]').text()).toContain('Read Gzip hex');
      expect(w.get<HTMLTextAreaElement>('#u03-input').element.value).toBe('my draft');
      expect(w.text()).not.toContain('1f8b08000000');
    } finally {
      w.unmount();
      readText.mockRestore();
    }
  });
});
