import type { ApiProject } from '@/bindings/ApiProject';
import type { ApiRequest } from '@/bindings/ApiRequest';
import type { MockRoute } from '@/bindings/MockRoute';

const products = [
  { id: 1, name: 'Notebook', price: 4.5, stock: 120 },
  { id: 2, name: 'Pencil', price: 0.8, stock: 640 },
  { id: 3, name: 'Folder', price: 2.25, stock: 0 },
];
const added = { id: 4, name: 'Ruler', price: 1.1, stock: 75 };
const text = (value: unknown) => JSON.stringify(value, null, 2);

/** A small shop that answers on this computer, so that a first request works without anything else. */
export function exampleProject(): ApiProject {
  const request = (name: string, method: string, path: string, description: string, body = ''): ApiRequest => ({
    name,
    method,
    address: '{{base}}' + path,
    description,
    query: [],
    headers: [],
    format: body ? 'json' : 'text',
    body,
  });
  const route = (method: string, path: string, status: number, body: unknown): MockRoute => ({
    method,
    path,
    status,
    headers: [{ kind: 'plain', name: 'Content-Type', value: 'application/json' }],
    delay: 0,
    body: text(body),
    table: null,
  });
  return {
    format: 2,
    name: 'Example shop',
    environments: [{ name: 'Local', variables: [{ kind: 'plain', name: 'base', value: '' }] }],
    requests: [
      request('List products', 'GET', '/products', 'Every product in the shop.'),
      request(
        'Add a product',
        'POST',
        '/products',
        'Keeps the number of the new product for the next request.',
        text({ name: added.name, price: added.price, stock: added.stock }),
      ),
      request('Look up the new product', 'GET', '/products/{{product}}', 'Send “Add a product” first.'),
    ],
    folders: [['Products'], ['Products'], ['Products']],
    checks: [
      [
        { kind: 'status', field: '', value: '200' },
        { kind: 'equals', field: '0.name', value: 'Notebook' },
      ],
      [
        { kind: 'status', field: '', value: '201' },
        { kind: 'capture', field: 'id', value: 'product' },
      ],
      [{ kind: 'equals', field: 'name', value: 'Ruler' }],
    ],
    samples: { seed: 1, tables: [] },
    routes: [
      route('GET', '/products', 200, products),
      route('POST', '/products', 201, added),
      route('GET', '/products/:id', 200, added),
    ],
  };
}
