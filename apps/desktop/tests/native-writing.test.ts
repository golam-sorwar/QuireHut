import { expect, it, vi } from 'vitest';
import { previewRewrite } from '@/lib/writing';
import { rewriteOffline } from '@/lib/bridge';

const host = vi.hoisted(() => ({ native: true, rewriteOffline: vi.fn() }));
vi.mock('@/lib/bridge', () => host);

it('uses only the selected text and action, without retrying a failed native edit', async () => {
  const request = { text: 'test sentence', action: 'rewrite' } as const;
  const controller = new AbortController();
  vi.mocked(rewriteOffline).mockRejectedValueOnce(new Error('Unavailable'));
  await expect(previewRewrite(request, controller.signal)).rejects.toThrow('Unavailable');
  expect(rewriteOffline).toHaveBeenCalledExactlyOnceWith(request.text, request.action);
  vi.mocked(rewriteOffline).mockResolvedValueOnce('Late suggestion');
  const pending = previewRewrite(request, controller.signal);
  controller.abort();
  await expect(pending).rejects.toMatchObject({ name: 'AbortError' });
});

it('refuses to rewrite without a trusted desktop host', async () => {
  try {
    host.native = false;
    await expect(
      previewRewrite({ text: 'can you please help', action: 'rewrite' }, new AbortController().signal),
    ).rejects.toThrow('Writing Assistant is unavailable.');
  } finally {
    host.native = true;
  }
});
