import { execFileSync } from 'node:child_process';
import { constants, cpSync, existsSync, lstatSync, realpathSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

// Keep Cargo's workspace features, but only link the programs a browser workflow can start.
export const browserBinaries = ['--bin', 'ff-harness', '--bin', 'quirehut-worker', '--bin', 'quirehut-cli'];

export function prepareFixtures(folder, template) {
  if (template) {
    // Let the filesystem share unchanged blocks where possible. Hard links would share edits too.
    cpSync(realpathSync(template), folder, {
      recursive: true,
      mode: constants.COPYFILE_FICLONE,
      filter(path) {
        const entry = lstatSync(path);
        if (!entry.isFile() && !entry.isDirectory()) throw new Error('Use regular files and folders in the fixture template');
        return true;
      },
    });
  }
  if (!existsSync(join(folder, 'survey.pdf'))) {
    execFileSync('python3', [fileURLToPath(new URL('../fixtures/make.py', import.meta.url)), folder]);
  }
}

export async function runWorkflows(names, workers, run) {
  // Give the two million-row workflows one worker. Starting them together near the end leaves
  // other workers idle and makes both workbooks compete for memory at the same time.
  const books = [],
    jobs = [];
  names.forEach((name, index) => {
    if (name === 'workbook-fill' || name === 'workbook-million') books.push(index);
    // The 500 document round trips can outlast the other workers in a targeted run.
    else if (name === 'document-random') jobs.unshift([index]);
    else jobs.push([index]);
  });
  if (books.length) jobs.unshift(books);
  let failed = 0;
  await Promise.all(
    Array.from({ length: Math.min(workers, jobs.length) }, async () => {
      while (jobs.length) {
        for (const index of jobs.shift()) {
          if (await run(names[index], index)) failed++;
        }
      }
    }),
  );
  return failed;
}
