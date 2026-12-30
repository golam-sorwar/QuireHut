import { mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import { nextTick } from 'vue';
import DiagnosticsWorkspace from '@/components/devtools/DiagnosticsWorkspace.vue';
import { verifyJwtSignature } from '@/lib/devtools/diagnostics';

const enc = new TextEncoder();
const hash = { HS256: 'SHA-256', HS384: 'SHA-384', HS512: 'SHA-512' } as const;
const b64url = (bytes: Uint8Array) =>
  btoa(String.fromCharCode(...bytes))
    .replace(/=+$/, '')
    .replace(/\+/g, '-')
    .replace(/\//g, '_');

/** Builds a token with the system's own HMAC, so the check is judged against an independent signer. */
async function token(alg: keyof typeof hash, key: string, payload: object, tamper = false) {
  const head = b64url(enc.encode(JSON.stringify({ alg, typ: 'JWT' })));
  const body = b64url(enc.encode(JSON.stringify(payload)));
  const secret = await crypto.subtle.importKey('raw', enc.encode(key), { name: 'HMAC', hash: hash[alg] }, false, ['sign']);
  const signature = new Uint8Array(await crypto.subtle.sign('HMAC', secret, enc.encode(head + '.' + body)));
  if (tamper) signature.set([signature[0]! ^ 0xff], 0);
  return head + '.' + body + '.' + b64url(signature);
}

it('confirms a pasted HS256 signature against the pasted key, offline', async () => {
  const good = await token('HS256', 's3cret', { sub: 'a' });
  expect(await verifyJwtSignature(good, 's3cret')).toEqual({
    state: 'verified',
    message: 'The signature matches this key.',
  });
  expect(await verifyJwtSignature(good, 'other')).toEqual({
    state: 'mismatch',
    message: 'The signature does not match this key.',
  });
  const tampered = await token('HS256', 's3cret', { sub: 'a' }, true);
  expect((await verifyJwtSignature(tampered, 's3cret')).state).toBe('mismatch');
  // The same check works for the longer hash lengths of the same family.
  for (const alg of ['HS384', 'HS512'] as const)
    expect((await verifyJwtSignature(await token(alg, 's3cret', { sub: 'a' }), 's3cret')).state).toBe('verified');
});

it('says plainly when the token, the key or the method is not one it can check', async () => {
  const good = await token('HS256', 's3cret', { sub: 'a' });
  expect(await verifyJwtSignature(good, '')).toEqual({
    state: 'incomplete',
    message: 'Enter the shared key to check the signature.',
  });
  expect(await verifyJwtSignature('no.signature', 's3cret')).toEqual({
    state: 'incomplete',
    message: 'This token has no signature to check.',
  });
  expect(await verifyJwtSignature(good.slice(0, -1) + '!', 's3cret')).toEqual({
    state: 'incomplete',
    message: 'The signature is not valid Base64URL.',
  });
  const head = b64url(enc.encode(JSON.stringify({ alg: 'RS256' })));
  const foreign = head + '.' + b64url(enc.encode('{"sub":"a"}')) + '.' + b64url(enc.encode('whatever'));
  expect(await verifyJwtSignature(foreign, 's3cret')).toEqual({
    state: 'unsupported',
    message: 'This page checks HS256, HS384 and HS512 signatures only. This token states RS256.',
  });
});

it('checks the signature in the page and keeps neither the key nor the verdict afterwards', async () => {
  localStorage.clear();
  sessionStorage.clear();
  try {
    const w = mount(DiagnosticsWorkspace, { props: { activeMode: 'jwt' } });
    await w.get<HTMLTextAreaElement>('#u06-jwt').setValue(await token('HS256', 's3cret', { sub: 'a' }));
    await w.get<HTMLInputElement>('[aria-label="Shared key for the signature"]').setValue('s3cret');
    await w.get('[data-testid="jwt-check-signature"]').trigger('click');
    await vi.waitFor(() => expect(w.get('[data-testid="jwt-signature-verdict"]').text()).toBe('The signature matches this key.'));
    expect(JSON.stringify(localStorage)).not.toContain('s3cret');
    expect(JSON.stringify(sessionStorage)).not.toContain('s3cret');
    // A changed token starts the check over and forgets the key with it.
    await w.get<HTMLTextAreaElement>('#u06-jwt').setValue(await token('HS256', 's3cret', { sub: 'b' }));
    await nextTick();
    expect((w.get<HTMLInputElement>('[aria-label="Shared key for the signature"]').element as HTMLInputElement).value).toBe('');
    expect(w.find('[data-testid="jwt-signature-verdict"]').exists()).toBe(false);
    w.unmount();
  } finally {
    localStorage.clear();
    sessionStorage.clear();
  }
});
