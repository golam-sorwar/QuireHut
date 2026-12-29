// Read-only build downloads. Keep integrity checks and installs outside the retry loop.
import { execFile, execFileSync } from 'node:child_process';
import { setTimeout as sleep } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import { promisify } from 'node:util';

const connection = new Set([5, 6, 7, 18, 28, 52, 55, 56, 92]);
const temporary = new Set([408, 429, 500, 502, 503, 504]);
const network = new Set([
  'ECONNRESET',
  'ECONNREFUSED',
  'ETIMEDOUT',
  'EAI_AGAIN',
  'ENETUNREACH',
  'EHOSTUNREACH',
  'UND_ERR_SOCKET',
  'UND_ERR_CONNECT_TIMEOUT',
  'UND_ERR_HEADERS_TIMEOUT',
  'UND_ERR_BODY_TIMEOUT',
]);

function delay(error, attempt) {
  const code = error.status ?? error.code;
  // Windows could not reach the server that says whether a certificate was withdrawn. The check stays
  // on and is asked again. Any other failed handshake stops at once.
  const unanswered = code === 35 && /CRYPT_E_REVOCATION_OFFLINE/.test(String(error.stderr ?? ''));
  const again =
    connection.has(code) ||
    unanswered ||
    (code === 22 && temporary.has(Number(error.stdout?.toString()))) ||
    network.has(error.cause?.code ?? code) ||
    error.name === 'TimeoutError' ||
    temporary.has(error.httpStatus);
  if (!again || attempt >= 3) throw error;
  const seconds = 2 ** attempt;
  console.warn('Interrupted download. Retrying in ' + seconds + 's (' + (attempt + 1) + ' of 3).');
  return seconds * 1000;
}

// Disable local curl configuration and use one retry budget. With -o only the
// HTTP status goes to stdout. This distinguishes a transient 503 from a 404.
const options = ['-q', '--proto', '=https', '--proto-redir', '=https', '-fsSL', '--write-out', '%{http_code}'];
const pauseSync = (ms) => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);

export function curl(args, { run = execFileSync, pause = pauseSync } = {}) {
  for (let attempt = 0; ; attempt++) {
    try {
      const result = run('curl', [...options, ...args], { maxBuffer: (4 << 20) + 3 });
      return result.subarray(0, -3);
    } catch (error) {
      pause(delay(error, attempt));
    }
  }
}

export async function retryDownload(request, pause = sleep) {
  for (let attempt = 0; ; attempt++) {
    try {
      return await request();
    } catch (error) {
      await pause(delay(error, attempt));
    }
  }
}

// Public release verification downloads several independent assets in parallel.
export function curlFile(args, { run = promisify(execFile), pause } = {}) {
  return retryDownload(() => run('curl', [...options, ...args]), pause);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) curl(process.argv.slice(2));
