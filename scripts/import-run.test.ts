import { expect, test } from 'bun:test';

async function run(args: string[], input: unknown, respond: (name: string, params: any) => unknown) {
  const server = Bun.serve({
    port: 0,
    hostname: '127.0.0.1',
    async fetch(request) {
      const { method, params, id } = await request.json() as any;
      if (!id) return new Response(null, { status: 202 });
      const value = method === 'initialize' ? {} : respond(params.name, params.arguments);
      const result = { isError: value === null, content: [{ type: 'text', text: JSON.stringify(value) }] };
      const data = JSON.stringify({ jsonrpc: '2.0', id, result });
      return new Response(id % 2 ? data : `data: ${data}\n\n`, { headers: { 'Mcp-Session-Id': 'fixture' } });
    },
  });
  try {
    const proc = Bun.spawn(['bun', 'skills/piu-backend-sync/scripts/piu.ts', ...args], {
      env: { ...Bun.env, PIU_MCP_URL: server.url.href },
      stdin: new Blob([JSON.stringify(input)]), stdout: 'pipe', stderr: 'pipe',
    });
    return { code: await proc.exited, output: await new Response(proc.stdout).text() };
  } finally {
    server.stop(true);
  }
}

test('verify reads flattened MCP requests, runs nested GETs once in order and reports failures', async () => {
  const calls: string[] = [];
  const req = (id: string, sort_order: number, method = 'GET') => ({ id, method, sort_order });
  const result = await run(['verify', 'p'], [], (name, args) => {
    if (name === 'get_project_overview') return { collection_tree: [{
      requests: [req('second', 2), req('first', 1), req('unsafe', 0, 'POST')],
      children: [{ requests: [req('third', 1, 'get'), req('first', 2)] }],
    }] };
    calls.push(args.request_id);
    return args.request_id === 'second' ? null : { status: 200 };
  });
  expect(calls).toEqual(['first', 'second', 'third']);
  expect(result.code).toBe(1);
  expect(result.output).toContain('Passed: 2');
});

test('batch preserves model IDs, skips duplicates and never counts a tool error as a creation', async () => {
  const route = { collection_id: 'c', name: 'Get', method: 'get', url: '/users/{id}', responseModelId: 'm' };
  const created: any[] = [];
  const result = await run(['batch-requests'], [route, route, { ...route, url: '/old' }, { ...route, url: '/bad' }], (name, args) => {
    if (name === 'list_requests') return { requests: [{ name: 'Get', method: 'GET', url: '/old' }] };
    const config = JSON.parse(args.config);
    created.push(config);
    return config.url === '/bad' ? null : { id: 'new' };
  });
  expect(created).toHaveLength(2);
  expect(created[0]).toMatchObject({ method: 'GET', url: '/users/{{id}}', responseModelId: 'm' });
  expect(JSON.parse(result.output)).toMatchObject({ created: 1, skipped: 2, failed: 1 });
  expect(result.code).toBe(1);
});

test('Hyperf accepts colored tables and normalizes combined methods and middleware', () => {
  const table = [
    '+--------+------------+--------+--------+----------------+',
    '| Server | Method     | URI    | Action | Middleware     |',
    '| http   | get | POST | /users | A::run | CorsMiddleware |',
    '|        |            |        |        | Auth           |',
    '|        |            |        |        | Auth           |',
  ].map(line => `  \x1b[32m${line}\x1b[0m`).join('\r\n');
  const result = Bun.spawnSync(['bun', 'skills/piu-hyperf-sync/scripts/parse-routes.ts'], {
    stdin: Buffer.from(table),
  });
  expect(JSON.parse(result.stdout.toString())).toEqual(['GET', 'POST'].map(method => ({
    server: 'http', method, uri: '/users', action: 'A::run', middleware: ['Auth'],
  })));
});
