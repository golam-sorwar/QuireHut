import assert from 'node:assert/strict';
import { test } from 'node:test';
import { automaticPublicationAllowed, owner } from './automation-policy.mjs';
import { rehearse } from './rehearse-release.mjs';

const service = 'quirehut-bot[bot]';
const product = ['crates/pdf/src/reflow.rs'];

test('a green synthetic candidate produces exactly one simulated promotion', async () => {
  const result = await rehearse({ files: product });
  assert.equal(result.public, true);
  assert.equal(result.publicWrites.length, 1);
  assert.equal(result.publicWrites[0].inputs.publish, 'true');
});

test('a verified service identity can promote one eligible product candidate', async () => {
  const result = await rehearse({ actor: service, service, files: product });
  assert.equal(result.public, true);
  assert.equal(result.publicWrites.length, 1);
});

test('unsafe rehearsal cases make zero public writes', async () => {
  const cases = [
    { ci: 'failure' },
    { mainSha: 'e'.repeat(40) },
    { signature: 'missing' },
    { artifact: 'expired' },
    { duplicatePromotion: true },
    { untrusted: true },
    { paused: true, actor: service, service },
    { actor: service, service, files: ['docs/signing.md'] },
    { actor: service, service, files: ['.github/automation-policy.mjs'] },
    { actor: service, service, historical: true, files: product },
    { actor: service, service, existingDraft: true, files: product },
    { actor: service, service, inFlight: true, files: product },
  ];
  for (const scenario of cases) {
    const result = await rehearse(scenario);
    assert.equal(result.publicWrites.length, 0, JSON.stringify(scenario) + ' ' + (result.error ?? ''));
    assert.notEqual(result.public, true, JSON.stringify(scenario));
  }
});

test('a lost promotion response never retries a public write', async () => {
  const result = await rehearse({ lostPromotion: true });
  assert.equal(result.publicWrites.length, 0);
  assert.equal(result.calls.filter((call) => call.inputs?.publish === 'true').length, 1);
  assert.match(result.error, /Ambiguous dispatch/);
});

test('setup, housekeeping, drafts, historical tags and in-flight releases stay unpublished', () => {
  assert(
    !automaticPublicationAllowed({
      files: ['.github/prepare-release.mjs', 'AGENTS.md'],
    }),
  );
  assert(!automaticPublicationAllowed({ files: ['docs/help.md', 'README.md'] }));
  assert(!automaticPublicationAllowed({ files: product, existingDraft: true }));
  assert(!automaticPublicationAllowed({ files: product, historical: true }));
  assert(!automaticPublicationAllowed({ files: product, inFlight: true }));
  assert(!automaticPublicationAllowed({ files: product, paused: true }));
  assert(automaticPublicationAllowed({ files: product }));
  assert.equal(owner, 'golam-sorwar');
});
