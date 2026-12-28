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
  assertCleanAttribution,
  cleanCommitMessage,
  isHumanCoauthor,
  squashMessage,
} from './automation-policy.mjs';
import { checkPullRequestBody, checkPullRequestTitle as checkTitle } from './check-pr-title.mjs';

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

test('human co-author credits stay and assistant trailers are refused', () => {
  const human = 'Co-Authored-By: Ada Lovelace <ada@example.com>';
  assert(isHumanCoauthor(human));
  assertCleanAttribution('Keep the reader smooth\n\n' + human);
  for (const line of [
    'Co-Authored-By: Cursor Agent <cursoragent@cursor.com>',
    'Co-authored-by: Claude <noreply@anthropic.com>',
    'Co-Authored-By: Codex <codex@openai.com>',
    'Generated-by: Copilot',
    'Generated-with: Grok Build',
    'Made-with: Cursor',
    'Assisted-by: Devin',
    'cursor-session: abc',
  ]) {
    assert(!isHumanCoauthor(line));
    assert.throws(() => assertCleanAttribution(line));
  }
});

test('promotional footers stay out of pull request bodies and squash messages', () => {
  const footer =
    '<div><a href="https://cursor.com/agents/bc-example">Open in Web</a> <a href="https://cursor.com/background-agent?bcId=bc-example">Open in Cursor</a></div>';
  assert.throws(() => assertCleanAttribution(footer));
  assert.equal(checkPullRequestBody('Keep the reader smooth.\n\n' + footer), 'Keep the reader smooth.');
  assert.equal(
    squashMessage('Keep the reader smooth.\n\nCo-Authored-By: Ada Lovelace <ada@example.com>\n\n' + footer),
    'Keep the reader smooth.\n\nCo-Authored-By: Ada Lovelace <ada@example.com>',
  );
  assert.equal(
    squashMessage('Keep the reader smooth.', [
      { commit: { message: 'Keep the reader smooth\n\nCo-Authored-By: Ada Lovelace <ada@example.com>' } },
      { commit: { message: 'Keep the reader smooth\n\nCo-authored-by: Ada Lovelace <ada@example.com>' } },
    ]),
    'Keep the reader smooth.\n\nCo-Authored-By: Ada Lovelace <ada@example.com>',
  );
  assert.equal(
    squashMessage('Keep the reader smooth.\n\nCo-Authored-By: Ada Lovelace <ada@example.com>', [
      { commit: { message: 'Keep the reader smooth\n\nCo-Authored-By: Ada Lovelace <ada@example.com>' } },
    ]),
    'Keep the reader smooth.\n\nCo-Authored-By: Ada Lovelace <ada@example.com>',
  );
  assert.equal(cleanCommitMessage('Keep the reader smooth.\n\nGenerated-with: Claude'), 'Keep the reader smooth.');
  assert.throws(() => checkPullRequestBody('Keep the reader smooth.\n\nCo-Authored-By: Cursor Agent <cursoragent@cursor.com>'));
});
