import { expect, test } from 'bun:test';

async function run(args: string[], input: unknown, respond: (name: string, params: any) => unknown, stateful = true) {
  const calls: Array<{ method: string; session: string | null }> = [];
  const proc = Bun.spawn(['bun', '--preload', './scripts/fixtures/mcp-fetch.ts', 'skills/piu-backend-sync/scripts/piu.ts', ...args], {
    env: { ...Bun.env, TEST_MCP_SESSION: stateful ? 'yes' : '' },
    stdin: new Blob([typeof input === 'string' ? input : JSON.stringify(input)]), stdout: 'pipe', stderr: 'pipe',
    ipc({ method, params, session }, child) {
      calls.push({ method, session });
      child.send(method === 'tools/call' ? respond(params.name, params.arguments) : {});
    },
  });
  return { code: await proc.exited, calls, output: await new Response(proc.stdout).text(), error: await new Response(proc.stderr).text() };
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

test('structured stdin arguments work for update, create and generic tool calls', async () => {
  const payload = { request_id: 'r', config: { method: 'GET', url: '/route' }, expected_version: 2 };
  for (const args of [['update-request', '--stdin'], ['create-request', '-'], ['tool', 'update_request', '--stdin']]) {
    const result = await run(args, payload, (name, params) => ({ name, params }));
    expect(result.code).toBe(0);
    expect(JSON.parse(result.output)).toEqual({
      name: args[0] === 'create-request' ? 'create_request' : 'update_request',
      params: args[0] === 'tool' ? payload : { ...payload, config: JSON.stringify(payload.config) },
    });
  }
});

test('malformed stdin fails locally without echoing payload', async () => {
  const result = await run(['update-request', '--stdin'], 'invalid-fixture', () => null);
  expect(result.code).toBe(1);
  expect(result.calls).toHaveLength(0);
  expect(result.error).toContain('Expected valid JSON');
  expect(result.error).not.toContain('invalid-fixture');
});

test('initializes once per batch even when no session header is issued', async () => {
  for (const stateful of [true, false]) {
    const input = [{ name: 'A' }, { name: 'B' }];
    const result = await run(['batch-collections'], input, (_, args) => ({ id: args.name }), stateful);
    expect(result.code).toBe(0);
    expect(result.calls.map(call => call.method)).toEqual(['initialize', 'notifications/initialized', 'tools/call', 'tools/call']);
    expect(result.calls.slice(1).every(call => call.session === (stateful ? 'fixture' : null))).toBe(true);
  }
});

test('batch links forward explicit overwrite only and models preserve scan keys', async () => {
  const echo = (name: string, args: unknown) => ({ name, args, errors: [] });
  const links = [{ request_id: 'r', model_type: 'response', model_id: 'm' }];
  for (const overwrite of [false, true]) {
    const result = await run(overwrite ? ['batch-links', '--overwrite'] : ['batch-links'], links, echo);
    expect(result.code).toBe(0);
    expect(JSON.parse(result.output).args).toEqual({ overwrite, links: JSON.stringify(links) });
  }
  const fields = [{ name: 'user', field_type: 'object', required: true, ref_model_key: 'User' }];
  const result = await run(['batch-models'], { project_id: 'p', models: [{ name: 'Data', scan_key: 'Data', fields }] }, echo);
  expect(result.code).toBe(0);
  expect(JSON.parse(JSON.parse(result.output).args.models)).toEqual([{ name: 'Data', scan_key: 'Data', fields: JSON.stringify(fields) }]);
});
