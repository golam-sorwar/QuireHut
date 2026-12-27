// Keeps the caches of main below the limit of the repository, and says what is stored.
//   node .github/ci-caches.mjs
// Variables that begin with EXPECTED name the entries to look for, one start of a key on each line. Only a run
// started by hand on main cleans. Whatever goes wrong here is a warning: a cache never decides about a check or a release.
import { execFileSync } from 'node:child_process';
import { appendFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const repo = 'golam-sorwar/QuireHut';
const main = 'refs/heads/main';
/** GitHub removes entries above 10 GB, the ones not used for longest first. */
const NOTICE_BYTES = 8.5e9;
/** A run that has just found an entry may still be downloading it. */
const IN_USE_MS = 15 * 60_000;
const PER_PAGE = 100;
/** Far more than the limit leaves room for. It only ends a list that never does. */
const MOST_PAGES = 50;

const gigabytes = (bytes) => `${(bytes / 1e9).toFixed(2)} GB`;
const isId = (value) => Number.isSafeInteger(value) && value > 0;

function isEntry(entry) {
  return (
    isId(entry?.id) &&
    [entry.key, entry.ref, entry.version].every((text) => typeof text === 'string' && text) &&
    [entry.created_at, entry.last_accessed_at].every((time) => typeof time === 'string' && Number.isFinite(Date.parse(time))) &&
    Number.isSafeInteger(entry.size_in_bytes) &&
    entry.size_in_bytes >= 0
  );
}

/** Every entry of the repository, or an error. A part of the list could make the newest entry look like an old one. */
export async function readCaches(get) {
  const entries = [];
  // Entries change place in the usual order as soon as a run reads them. The time they were made stays.
  const query = `per_page=${PER_PAGE}&sort=created_at&direction=asc`;
  for (let page = 1, total; page === 1 || entries.length < total; page++) {
    const answer = await get(`actions/caches?${query}&page=${page}`);
    const list = answer?.actions_caches;
    if (!Array.isArray(list) || !Number.isSafeInteger(answer.total_count) || !list.every(isEntry))
      throw new Error('The list of caches could not be understood.');
    total ??= answer.total_count;
    entries.push(...list);
    const more = entries.length < total;
    if (answer.total_count !== total || entries.length > total || (more && (list.length !== PER_PAGE || page === MOST_PAGES)))
      throw new Error('The list of caches is not complete.');
  }
  if (new Set(entries.map((entry) => entry.id)).size !== entries.length) throw new Error('The list of caches repeats an entry.');
  return entries;
}

/**
 * The Rust entries of main that a newer one has replaced.
 *
 * The Rust action ends a key with the system, the processor, a hash of the compiler and its settings, and a hash of
 * the locked libraries. Without an exact match it takes the newest entry that differs in the last hash alone. So
 * only that hash may differ here. The version stands for the stored paths: a job never finds an entry of another one.
 */
export function replaced(entries, now) {
  const groups = new Map();
  for (const entry of entries) {
    const prefix = /^(v0-rust-.+-(?:Linux|Darwin|Windows_NT)-(?:x64|arm64)-[0-9a-f]{8})-[0-9a-f]{8}$/.exec(entry.key)?.[1];
    if (!prefix || entry.ref !== main) continue;
    const name = `${prefix} ${entry.version}`;
    groups.set(name, [...(groups.get(name) ?? []), entry]);
  }
  return [...groups.values()].flatMap((group) => {
    const newest = Math.max(...group.map((entry) => Date.parse(entry.created_at)));
    return group.filter((entry) => Date.parse(entry.created_at) < newest && now - Date.parse(entry.last_accessed_at) > IN_USE_MS);
  });
}

function summary(entries, removed, expected) {
  const stored = entries.filter((entry) => entry.ref === main);
  const total = entries.reduce((sum, entry) => sum + entry.size_in_bytes, 0);
  const lines = ['### Caches', ''];
  if (expected.length) {
    lines.push('| On main | Size | Entry |', '| --- | ---: | --- |');
    for (const start of expected) {
      const found = stored.filter((entry) => entry.key.startsWith(start));
      const size = found.reduce((sum, entry) => sum + entry.size_in_bytes, 0);
      lines.push(`| ${found.length ? 'found' : 'missing'} | ${found.length ? gigabytes(size) : '–'} | ${start} |`);
    }
    lines.push('');
  }
  lines.push(`${removed} replaced Rust ${removed === 1 ? 'entry was' : 'entries were'} deleted.`);
  lines.push(`${entries.length} entries, ${gigabytes(total)} on all branches together.`);
  if (total > NOTICE_BYTES) {
    const text = `The caches take ${gigabytes(total)}. Above the limit of 10 GB GitHub removes those not used for longest.`;
    lines.push('', text);
    console.log(`::notice::${text}`);
  }
  const text = `${lines.join('\n')}\n`;
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `\n${text}`);
  console.log(text);
}

async function clean() {
  const { GITHUB_REPOSITORY, GITHUB_REF, GITHUB_EVENT_NAME } = process.env;
  if (GITHUB_REPOSITORY !== repo || GITHUB_REF !== main || GITHUB_EVENT_NAME !== 'workflow_dispatch') {
    console.log('Only a run started by hand on main cleans the caches.');
    return;
  }
  const api = (method, path) =>
    execFileSync('gh', ['api', '--method', method, `repos/${repo}/${path}`], {
      encoding: 'utf8',
      stdio: 'pipe',
      maxBuffer: 8 << 20,
      timeout: 30_000,
    });
  let entries = await readCaches((path) => JSON.parse(api('GET', path)));
  const gone = new Set();
  for (const { id, key } of replaced(entries, Date.now())) {
    try {
      // By number: a key can belong to entries of other branches as well.
      api('DELETE', `actions/caches/${id}`);
      gone.add(id);
      console.log(`Deleted ${key}.`);
    } catch {
      console.log(`::warning::The replaced cache entry ${id} could not be deleted.`);
    }
  }
  entries = entries.filter((entry) => !gone.has(entry.id));
  const expected = Object.entries(process.env)
    .filter(([name]) => name.startsWith('EXPECTED'))
    .flatMap(([, value]) => value.split('\n').map((line) => line.trim()));
  summary(entries, gone.size, expected.filter(Boolean));
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    await clean();
  } catch {
    // The error can hold the answer of the server. The log needs only what it means.
    console.log('::warning::The caches could not be checked completely. Without a complete list nothing is deleted.');
  }
}
