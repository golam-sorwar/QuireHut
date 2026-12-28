// Trusted identities, pause state and policy revision come from repository variables or this
// default-branch module. A feature pull request cannot change those variables.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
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

function pauseToken(env = process.env) {
  return env.QUIREHUT_VARIABLES_TOKEN || env.GH_TOKEN || env.GITHUB_TOKEN || '';
}

export function readPauseVariable(env = process.env) {
  const token = pauseToken(env);
  assert(token, 'The pause switch could not be read');
  try {
    const output = execFileSync('gh', ['api', 'repos/' + repo + '/actions/variables/' + pauseVariable], {
      encoding: 'utf8',
      timeout: 60000,
      maxBuffer: 8 << 20,
      env: { ...process.env, GH_TOKEN: token, GITHUB_TOKEN: token },
      stdio: ['pipe', 'pipe', 'pipe'],
    });
    const variable = JSON.parse(output);
    assert.equal(typeof variable?.value, 'string');
    return variable.value;
  } catch (error) {
    const text = String(error.stderr ?? '') + String(error.stdout ?? '') + String(error.message ?? '');
    if (/\b404\b/.test(text) || /Not Found/i.test(text)) return '';
    throw new Error('The pause switch could not be read');
  }
}

export function refreshPause(env = process.env, read = readPauseVariable, actor = env.GITHUB_ACTOR) {
  if (isOwnerLogin(actor)) return env;
  try {
    env[pauseVariable] = read(env);
    delete env.QUIREHUT_PAUSE_UNREADABLE;
  } catch {
    env.QUIREHUT_PAUSE_UNREADABLE = 'true';
  }
  if (isPaused(env)) throw new Error('Automation is paused');
  return env;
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

const vendor =
  /\b(?:cursor(?:\s+agent)?|grok(?:\s+build)?|claude|anthropic|codex|openai|copilot|windsurf|devin|chatgpt|gemini|aider)\b/i;
const vendorMail = /@(?:cursor\.com|anthropic\.com|openai\.com|githubcopilot\.com|x\.ai)\b/i;
const trailer = /^\s*(co-authored-by|generated-by|generated-with|made-with|assisted-by)\s*:\s*(.*)$/i;
const generated = /\b(?:generated|made|assisted)\s+(?:with|by)\b/i;
const session = /^\s*[a-z]+-session\s*:/i;
const promotional =
  /cursor\.com\/(?:agents|background-agent)|cursor\.com\/assets\/images\/open-in-|open in cursor|open in web|cursor_agent_pr_body_/i;
const assistantPhrase = /\b(?:grok build|cursor agent|github copilot)\b/i;

export function isHumanCoauthor(line) {
  const match = trailer.exec(String(line ?? ''));
  if (!match || match[1].toLowerCase() !== 'co-authored-by') return false;
  const value = match[2].trim();
  return Boolean(value) && !vendor.test(value) && !vendorMail.test(value) && !/\[bot\]/i.test(value);
}

export function isForbiddenAttributionLine(line) {
  const text = String(line ?? '');
  if (!text.trim()) return false;
  if (session.test(text) || promotional.test(text)) return true;
  const match = trailer.exec(text);
  if (match) {
    if (match[1].toLowerCase() === 'co-authored-by') return !isHumanCoauthor(text);
    return vendor.test(match[2]) || vendorMail.test(match[2]) || generated.test(text);
  }
  return (generated.test(text) && vendor.test(text)) || assistantPhrase.test(text);
}

export function promotionalFooter(text) {
  return promotional.test(String(text ?? ''));
}

export function attributionProblems(text) {
  const problems = [];
  const source = String(text ?? '');
  if (promotionalFooter(source)) problems.push('Promotional footer or agent session link');
  for (const line of source.split(/\r?\n/)) if (isForbiddenAttributionLine(line)) problems.push(line.trim());
  return [...new Set(problems)];
}

export function assertCleanAttribution(text) {
  const problems = attributionProblems(text);
  assert.equal(problems.length, 0, 'Remove assistant trailers, branding and promotional footers');
  return true;
}

export function stripPromotional(text) {
  return String(text ?? '')
    .replace(/<!--\s*CURSOR_AGENT_PR_BODY_(?:BEGIN|END)\s*-->/gi, '')
    .replace(/<div>[\s\S]*?(?:cursor\.com\/(?:agents|background-agent)|open in cursor|open in web)[\s\S]*?<\/div>/gi, '')
    .split(/\r?\n/)
    .filter((line) => !promotional.test(line))
    .join('\n')
    .replace(/\n{3,}/g, '\n\n')
    .trim();
}

export function cleanCommitMessage(text) {
  const kept = stripPromotional(text)
    .split(/\r?\n/)
    .filter((line) => !isForbiddenAttributionLine(line) || isHumanCoauthor(line));
  const message = kept.join('\n').trim();
  assertCleanAttribution(message);
  return message;
}

export function squashMessage(body, commits = []) {
  const message = stripPromotional(body ?? '');
  assertCleanAttribution(message);
  const seen = new Set(
    message
      .split(/\r?\n/)
      .map((line) => line.trim().toLowerCase())
      .filter(Boolean),
  );
  const credits = [];
  for (const commit of commits) {
    const text = typeof commit === 'string' ? commit : (commit?.commit?.message ?? '');
    for (const line of text.split(/\r?\n/)) {
      const credit = line.trim();
      if (!isHumanCoauthor(credit)) continue;
      const key = credit.toLowerCase();
      if (seen.has(key)) continue;
      seen.add(key);
      credits.push(credit);
    }
  }
  const combined = credits.length ? [message, credits.join('\n')].filter(Boolean).join('\n\n') : message;
  assertCleanAttribution(combined);
  return combined;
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
