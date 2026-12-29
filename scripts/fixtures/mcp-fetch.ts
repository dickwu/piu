// Preload only in a test subprocess. Use IPC to exercise the CLI without a network listener.
globalThis.fetch = (async (_url: string, init: RequestInit) => {
  const { method, params, id } = JSON.parse(String(init.body));
  const session = new Headers(init.headers).get('Mcp-Session-Id');
  const reply = new Promise(resolve => process.once('message', resolve));
  process.send!({ method, params, session });
  const value = await reply;
  if (!id) return new Response(null, { status: 202 });
  const result = { isError: value === null, content: [{ type: 'text', text: JSON.stringify(value) }] };
  const data = JSON.stringify({ jsonrpc: '2.0', id, result });
  const headers = new Headers();
  if (Bun.env.TEST_MCP_SESSION) headers.set('Mcp-Session-Id', 'fixture');
  return new Response(id % 2 ? data : `data: ${data}\n\n`, { headers });
}) as typeof fetch;
