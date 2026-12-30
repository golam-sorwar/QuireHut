import vue from '@vitejs/plugin-vue';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';

const address = process.env.FF_HARNESS ?? 'http://127.0.0.1:4801';
const port = Number(/^http:\/\/(?:127\.0\.0\.1|localhost):([1-9]\d{0,4})\/?$/.exec(address)?.[1]);
if (!port || port < 1024 || port > 65535) throw new Error('FF_HARNESS must name a local HTTP test port.');
const harness = `http://127.0.0.1:${port}`;
export default defineConfig({
  plugins: [vue()],
  resolve: { alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) } },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    cors: false,
    proxy: {
      '^/(?:call|take|events|ffmedia/(?:[^/?]+|take/[^/?]+/preview))$': {
        target: harness,
        changeOrigin: true,
        bypass(req) {
          const { host, origin, authorization } = req.headers;
          if (host !== 'localhost:1420' && host !== '127.0.0.1:1420') return false;
          if (authorization !== undefined) return false;
          // Only translate the development page's own origin. A media GET can omit it.
          if (origin === undefined && req.method === 'GET' && req.url?.startsWith('/ffmedia/')) return;
          if (origin !== `http://${host}`) return false;
          req.headers.origin = harness;
        },
      },
    },
  },
  build: { target: ['chrome105', 'safari15'], modulePreload: false, assetsInlineLimit: 0 },
  test: { environment: 'happy-dom', include: ['tests/**/*.test.ts'] },
});
