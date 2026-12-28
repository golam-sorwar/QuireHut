// Trusted identities, pause state and policy revision come from repository variables or this
// default-branch module. A feature pull request cannot change those variables.
import assert from 'node:assert/strict';
import { pathToFileURL } from 'node:url';

export const repo = 'golam-sorwar/QuireHut';
export const owner = 'golam-sorwar';
export const policyRevision = 'quirehut-autonomy-1';
export const pauseVariable = 'QUIREHUT_AUTOMATION_PAUSED';
export const identityVariable = 'QUIREHUT_SERVICE_IDENTITY';
export const revisionVariable = 'QUIREHUT_POLICY_REVISION';

const identityPattern = /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,37}[A-Za-z0-9])?(?:\[bot\])?$/;
const unpaused = new Set(['', 'false', '0', 'off', 'no']);
const housekeeping = [
  /^docs\//,
  /^\.github\//,
  /^(?:AGENTS|CONTRIBUTING|README|CHANGELOG|CLA(?:UDE)?|GEMINI|CODE_OF_CONDUCT)\.md$/,
  /^(?:LICENSE|NOTICE)$/,
];

export function serviceIdentity(env = process.env) {
  const value = env[identityVariable];
  if (value == null || value === '') return '';
  const login = String(value).trim();
  assert.match(login, identityPattern, 'Invalid service identity');
  assert.notEqual(login, owner, 'The service identity must be distinct from the owner');
  return login;
}

export function trustedLogins(env = process.env) {
  const logins = new Set([owner]);
  const service = serviceIdentity(env);
  if (service) logins.add(service);
  return logins;
}

export function isTrustedLogin(login, env = process.env) {
  return typeof login === 'string' && trustedLogins(env).has(login);
}

export function isOwnerLogin(login) {
  return login === owner;
}

export function isPaused(env = process.env) {
  if (env.QUIREHUT_PAUSE_UNREADABLE === 'true') return true;
  const raw = env[pauseVariable];
  if (raw == null) return false;
  const value = String(raw).trim().toLowerCase();
  if (value.startsWith('${{')) return true;
  return !unpaused.has(value);
}

export function currentPolicyRevision(env = process.env) {
  const expected = env[revisionVariable];
  if (expected == null || expected === '') return policyRevision;
  const value = String(expected).trim();
  assert(!value.startsWith('${{'), 'Policy revision could not be read');
  assert.equal(value, policyRevision, 'Policy revision mismatch');
  return policyRevision;
}

export function squashSubject(title, number) {
  assert(Number.isSafeInteger(number) && number > 0);
  assert(typeof title === 'string' && !/[\r\n]/.test(title));
  return title.trim() + ' (#' + number + ')';
}

export function squashFits(title, number) {
  try {
    const subject = squashSubject(title, number);
    return subject.length <= 72 && !title.trim().endsWith('.') && !/^[a-z]+(\([^)]*\))?!?: /.test(title.trim());
  } catch {
    return false;
  }
}

// GitHub normally appends the PR number after the checked subject. Supply
// the final title ourselves so production CI sees a subject that still fits.
export function squashTitle(title, number) {
  assert(Number.isSafeInteger(number) && number > 0);
  assert(typeof title === 'string' && !/[\r\n]/.test(title));
  const subject = title.trim();
  assert(
    subject && subject.length <= 72 && !subject.endsWith('.') && !/^[a-z]+(\([^)]*\))?!?: /.test(subject),
    'Choose a plain PR title of at most 72 characters before merging.',
  );
  const suffix = ' (#' + number + ')';
  return subject.endsWith(suffix) || subject.length + suffix.length > 72 ? subject : subject + suffix;
}

export function housekeepingOnly(files) {
  return Array.isArray(files) && files.length > 0 && files.every((file) => housekeeping.some((pattern) => pattern.test(file)));
}

export function setupChange(files) {
  return (
    Array.isArray(files) &&
    files.some((file) =>
      /^(?:\.github\/(?:automation-policy|owner-merge|prepare-release|release-authority|release-site|ci-recover|rehearse-release)|AGENTS\.md|CONTRIBUTING\.md|docs\/(?:signing|specification-notes)\.md)/.test(
        file,
      ),
    )
  );
}

export function automaticPublicationAllowed({ files, paused = false, historical = false, existingDraft = false, inFlight = false } = {}) {
  if (paused || historical || existingDraft || inFlight) return false;
  if (!Array.isArray(files) || !files.length) return false;
  if (setupChange(files) || housekeepingOnly(files)) return false;
  return true;
}

export function authorizeActor(env, { emergency = false } = {}) {
  assert.equal(env.GITHUB_REPOSITORY, repo);
  assert(isTrustedLogin(env.GITHUB_ACTOR, env), 'Untrusted actor');
  assert.equal(env.GITHUB_TRIGGERING_ACTOR, env.GITHUB_ACTOR);
  currentPolicyRevision(env);
  if (!emergency && isPaused(env) && !isOwnerLogin(env.GITHUB_ACTOR)) throw new Error('Automation is paused');
  if (!emergency && isPaused(env) && env.QUIREHUT_REQUIRE_UNPAUSED === 'true') throw new Error('Automation is paused');
  return env.GITHUB_ACTOR;
}

export function authorizeAutomation(env) {
  authorizeActor(env);
  if (isPaused(env)) throw new Error('Automation is paused');
  currentPolicyRevision(env);
  return true;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const command = process.argv[2] ?? 'status';
  if (command === 'paused') {
    if (isPaused(process.env)) {
      console.error('Automation is paused');
      process.exit(1);
    }
  } else if (command === 'dispatch') {
    authorizeAutomation(process.env);
  } else {
    currentPolicyRevision(process.env);
    console.log(
      JSON.stringify({
        repo,
        owner,
        service: serviceIdentity(process.env),
        paused: isPaused(process.env),
        policyRevision,
      }),
    );
  }
}
