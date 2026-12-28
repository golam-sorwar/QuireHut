// Puts the long output of an engine build into a file: thousands of lines from other projects would hide our own warnings.
// The workflows publish vendor/logs when a build fails. This file has no part in what is built, so it is in no cache key.
import { execFileSync } from 'node:child_process';
import { closeSync, mkdirSync, openSync, readFileSync, writeFileSync, writeSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const logs = join(dirname(fileURLToPath(import.meta.url)), '..', 'vendor', 'logs');
const shown = 200;

// A build needs no key and no network, so it is not told about them and cannot write them into its log.
const secret = /TOKEN|SECRET|PASSW|PRIVATE|CREDENTIAL|CERTIFICATE|P12|_KEY$|_PROXY$|^APPLE_|^TAURI_/i;
const harmless = (env) => Object.fromEntries(Object.entries(env).filter(([name]) => !secret.test(name)));

export function buildLog(name, folder = logs) {
  const file = join(folder, `${name}.log`);
  mkdirSync(folder, { recursive: true });
  writeFileSync(file, '');
  console.log(`The output of the compilers goes to ${file}`);
  let current;
  return {
    /** Names the library that is built from here on, in the console as well. */
    part(title) {
      if (title === current) return;
      current = title;
      console.log(`Building ${title}`);
    },
    run(program, args, options = {}) {
      const to = openSync(file, 'a');
      try {
        writeSync(to, `\n$ ${[program, ...args].join(' ')}\n`);
        execFileSync(program, args, { ...options, env: harmless(options.env ?? process.env), stdio: ['ignore', to, to] });
      } catch (error) {
        const lines = readFileSync(file, 'utf8').trimEnd().split(/\r?\n/);
        console.error(`${lines.slice(-shown).join('\n')}\n\nThe build failed. These are the last lines of ${file}`);
        throw error;
      } finally {
        closeSync(to);
      }
    },
  };
}
