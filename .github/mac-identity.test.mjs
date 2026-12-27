import { test } from 'node:test';
import { throws, equal } from 'node:assert/strict';
import { checkConfig, pin, verifyLeaf } from './mac-identity.mjs';

const fingerprint = 'a'.repeat(64);

test('the first pin requires both credentials and cannot replace a different release identity', () => {
  equal(pin(undefined), '');
  equal(pin(fingerprint.toUpperCase() + '\n'), fingerprint);
  for (const invalid of ['', 'z'.repeat(64), fingerprint + 'x']) throws(() => pin(invalid));
  checkConfig('', '', '', '', false);
  checkConfig('', '', '', '', true);
  checkConfig('', fingerprint, 'key', 'password', false);
  checkConfig(fingerprint, fingerprint, 'key', 'password', false);
  throws(() => checkConfig(fingerprint, '', '', '', false));
  throws(() => checkConfig(fingerprint, 'b'.repeat(64), 'key', 'password', false));
  throws(() => checkConfig('', fingerprint, 'key', 'password', true));
  throws(() => checkConfig('', fingerprint, 'key', '', false));
  throws(() => checkConfig('', fingerprint, '', '', false));
  throws(() => checkConfig('', '', 'key', 'password', false));
});

test('both the imported and final signing certificate must match the pinned bytes', () => {
  const known = 'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad';
  verifyLeaf(Buffer.from('abc'), known);
  throws(() => verifyLeaf(Buffer.from('xyz'), known));
});
