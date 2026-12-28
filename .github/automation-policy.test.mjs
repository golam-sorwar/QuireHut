import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  authorizeAutomation,
  automaticPublicationAllowed,
  currentPolicyRevision,
  isPaused,
  isTrustedLogin,
  owner,
  policyRevision,
  squashFits,
} from './automation-policy.mjs';
import { checkPullRequestTitle as checkTitle } from './check-pr-title.mjs';

test('the pause switch fails closed for unexpected values and stays off only when explicitly clear', () => {
  assert(!isPaused({}));
  assert(!isPaused({ QUIREHUT_AUTOMATION_PAUSED: '' }));
  assert(!isPaused({ QUIREHUT_AUTOMATION_PAUSED: 'false' }));
  assert(isPaused({ QUIREHUT_AUTOMATION_PAUSED: 'true' }));
  assert(isPaused({ QUIREHUT_AUTOMATION_PAUSED: 'yes' }));
  assert(isPaused({ QUIREHUT_AUTOMATION_PAUSED: '${{ vars.QUIREHUT_AUTOMATION_PAUSED }}' }));
  assert(isPaused({ QUIREHUT_PAUSE_UNREADABLE: 'true' }));
});

test('only the owner and a configured service identity are trusted', () => {
  assert(isTrustedLogin(owner));
  assert(!isTrustedLogin('quirehut-bot[bot]'));
  assert(isTrustedLogin('quirehut-bot[bot]', { QUIREHUT_SERVICE_IDENTITY: 'quirehut-bot[bot]' }));
  assert.throws(() => isTrustedLogin('x', { QUIREHUT_SERVICE_IDENTITY: 'not a login' }));
});

test('dispatch requires a trusted actor, matching policy revision and an unpaused repository', () => {
  const env = {
    GITHUB_REPOSITORY: 'golam-sorwar/QuireHut',
    GITHUB_ACTOR: owner,
    GITHUB_TRIGGERING_ACTOR: owner,
  };
  assert(authorizeAutomation(env));
  assert.equal(currentPolicyRevision(env), policyRevision);
  assert.throws(() => authorizeAutomation({ ...env, QUIREHUT_AUTOMATION_PAUSED: 'true' }));
  assert.throws(() => authorizeAutomation({ ...env, GITHUB_ACTOR: 'other', GITHUB_TRIGGERING_ACTOR: 'other' }));
  assert.throws(() => currentPolicyRevision({ QUIREHUT_POLICY_REVISION: 'other' }));
});

test('a pull request title must leave room for the squash suffix', () => {
  assert.equal(checkTitle('Keep squash titles within the subject limit', 20), 'Keep squash titles within the subject limit (#20)');
  assert.throws(() => checkTitle('Reduce gaps when scrolling scanned PDFs and release idle reader data', 19));
  assert(!squashFits('Reduce gaps when scrolling scanned PDFs and release idle reader data', 19));
  assert(automaticPublicationAllowed({ files: ['crates/pdf/src/lib.rs'] }));
});
