import { expect, test } from 'bun:test';

const separator = '+--------+------------+--------+--------+----------------+';
const header = '| Server | Method     | URI    | Action | Middleware     |';
const route = '| http   | GET|POST   | /users | A::run | Auth           |';
const continuation = '|        |            |        |        | Audit          |';

function parse(...lines: string[]) {
  return Bun.spawnSync(['bun', 'skills/piu-hyperf-sync/scripts/parse-routes.ts'], {
    stdin: Buffer.from(lines.join('\n')),
  });
}

test('deduplicates normalized Hyperf routes in order without losing distinct actions or middleware', () => {
  const result = parse(separator, header, separator, route, continuation, route, continuation,
    route.replace('GET|POST', 'get     '), continuation, route.replace('A::run', 'B::run'), route, separator);
  expect(result.exitCode).toBe(0);
  expect(JSON.parse(result.stdout.toString())).toEqual(
    [['A::run', ['Auth', 'Audit']], ['B::run', ['Auth']], ['A::run', ['Auth']]].flatMap(
      ([action, middleware]) => ['GET', 'POST'].map(method => ({ server: 'http', method, uri: '/users', action, middleware })),
    ),
  );
});

for (const [name, lines] of Object.entries({
  'header only': [separator, header, separator],
  'unrelated table': [separator, header.replace('Server', 'Worker'), route],
  'missing header': [separator, route],
  'orphan middleware': [separator, header, continuation],
  'invalid continuation': [separator, header, route, route.replace('http', '    ')],
  'truncated row': [separator, header, route, route.slice(0, -1)],
  'broken delimiter': [separator, header, route.replace('| /users', '  /users')],
  'missing action': [separator, header, route.replace('A::run', '      ')],
  'invalid URI': [separator, header, route.replace('/users', 'users ')],
  'invalid method': [separator, header, route.replace('GET|POST', 'GET||PUT')],
  'malformed line': [separator, header, route, 'bad input'],
})) {
  test(`rejects Hyperf input with ${name} without emitting partial data`, () => {
    const result = parse(...lines);
    expect(result.exitCode).not.toBe(0);
    expect(result.stdout.toString()).toBe('');
    expect(result.stderr.toString()).toContain('Hyperf');
  });
}
