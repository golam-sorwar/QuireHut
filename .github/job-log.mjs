import { spawnSync } from 'node:child_process';
import { stripVTControlCharacters } from 'node:util';

const limit = 8 << 20;

// A job can print untrusted text, including workflow commands. Keep both pipes
// private and never attach their contents to an exception or a runner message.
export function readJobLog(repo, id, { maxBytes = limit } = {}) {
  if (repo !== 'golam-sorwar/QuireHut' || !/^[1-9]\d*$/.test(id) || !Number.isSafeInteger(Number(id)))
    throw new Error('Invalid job log request');
  if (!Number.isSafeInteger(maxBytes) || maxBytes < 1 || maxBytes > limit) throw new Error('Invalid job log size limit');
  const endpoint = 'repos/' + repo + '/actions/jobs/' + id + '/logs';
  const fetch = (...flags) =>
    spawnSync('gh', ['api', ...flags, endpoint], {
      stdio: ['ignore', 'pipe', 'pipe'],
      maxBuffer: maxBytes,
      timeout: 30000,
    });

  let result = fetch('--allow-escape-sequences');
  // Older clients reject the flag before issuing a request. No server error,
  // truncated response or ordinary CLI failure should trigger a second read.
  if (
    !result.error &&
    result.status > 0 &&
    !result.stdout.length &&
    /^unknown flag: --allow-escape-sequences(?:\r?\n|$)/.test(result.stderr.toString())
  )
    result = fetch();
  if (result.error || result.status !== 0 || result.stdout.length > maxBytes)
    throw new Error('Could not read the complete job log within the size and time limits');
  return stripVTControlCharacters(result.stdout.toString('utf8'));
}
