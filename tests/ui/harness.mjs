import { spawn } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { request as httpRequest } from 'node:http';

/** Keep the driver's credentials in the parent and its private pipe, out of the page and worker. */
export async function startHarness(binary, dist, state, port, { worker, cwd, env } = {}) {
  if (!Number.isInteger(port) || port < 1 || port > 65535) throw new Error('Invalid harness port');
  const url = `http://127.0.0.1:${port}`;
  const token = randomBytes(32).toString('hex');
  const args = ['--token-stdin', dist, state, String(port)];
  if (worker) args.push(worker);
  const server = spawn(binary, args, { cwd, env, stdio: ['pipe', 'pipe', 'inherit'] });
  await new Promise((ok, no) => {
    server.once('error', no);
    server.once('exit', (code) => no(new Error(`The harness stopped before listening (${code})`)));
    server.stdin.once('error', no);
    server.stdout.once('data', ok);
    server.stdin.end(token);
  });
  // Connect directly, even when the parent uses an HTTP proxy. Never follow a redirect with the token.
  const request = (path, body) =>
    new Promise((resolve, reject) => {
      const req = httpRequest({ host: '127.0.0.1', port, path, method: 'POST', agent: false }, (res) => {
        resolve(new Response(res, { status: res.statusCode, headers: res.headers }));
      });
      req.once('error', reject);
      req.setHeader('Authorization', `Bearer ${token}`);
      req.end(JSON.stringify(body));
    });
  return { server, url, request };
}
