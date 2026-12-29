#!/usr/bin/env bun
/**
 * Parse Hyperf `describe:routes` ASCII table output → JSON.
 *
 * Usage:
 *   (cd "$CLEAN_COPY" && php bin/hyperf.php describe:routes) | bun parse-routes.ts
 *   bun parse-routes.ts < routes.txt
 *
 * Output: JSON array of route objects:
 *   [{"server":"http","method":"POST","uri":"/user/task/create",
 *     "action":"App\\Controller\\User\\UserTaskController::create",
 *     "middleware":["AuthToken"]}]
 */

import { stripVTControlCharacters } from "node:util"

interface Route {
  server: string
  method: string
  uri: string
  action: string
  middleware: string[]
}

const input = await Bun.stdin.text()
const lines = stripVTControlCharacters(input).split(/\r?\n/).map(line => line.trim())

// Detect column boundaries from the first separator line.
// The separator looks like: +--------+----------+------...+
// We parse by fixed positions because the Method column can
// contain literal "|" characters (e.g. "GET|POST").
function parseColumnBoundaries(separator: string): number[] {
  const positions: number[] = []
  for (let i = 0; i < separator.length; i++) {
    if (separator[i] === "+") positions.push(i)
  }
  return positions
}

function extractCells(line: string, boundaries: number[]): string[] {
  const cells: string[] = []
  for (let i = 0; i < boundaries.length - 1; i++) {
    // Content sits between boundary[i]+1 and boundary[i+1]-1 (the | chars)
    const raw = line.slice(boundaries[i] + 1, boundaries[i + 1])
    cells.push(raw.trim())
  }
  return cells
}

function fail(message: string): never {
  console.error(`Invalid Hyperf describe:routes table: ${message}`)
  process.exit(1)
}

const start = lines.findIndex(line => /^\+(?:-+\+){5}$/.test(line))
if (start < 0) fail("expected a five-column separator")
const separator = lines[start]
const boundaries = parseColumnBoundaries(separator)
const headers = ["server", "method", "uri", "action", "middleware"]
const routes: Route[] = []
let hasHeader = false

for (let i = start + 1; i < lines.length; i++) {
  const line = lines[i]
  if (!line || line === separator) continue
  if (line.length !== separator.length || boundaries.some(index => line[index] !== "|")) {
    fail(`malformed columns at line ${i + 1}`)
  }

  const cells = extractCells(line, boundaries)
  if (!hasHeader) {
    if (!headers.every((name, index) => cells[index].toLowerCase() === name)) {
      fail("expected Server | Method | URI | Action | Middleware")
    }
    hasHeader = true
    continue
  }

  const [server, method, uri, action, mw] = cells
  const middleware = mw.split("\\").pop()
  if (server) {
    if (!method.split("|").every(m => /^[a-z][a-z0-9-]*$/i.test(m.trim())) ||
        !uri.startsWith("/") || !action) {
      fail(`invalid method, URI or action at line ${i + 1}`)
    }
    routes.push({ server, method, uri, action, middleware: middleware ? [middleware] : [] })
  } else {
    const current = routes.at(-1)
    if (!current || method || uri || action || !middleware) {
      fail(`invalid middleware continuation at line ${i + 1}`)
    }
    current.middleware.push(middleware)
  }
}
if (!routes.length) fail("no routes found")

// Deduplicate after reading continuations so distinct middleware chains survive.
const expanded: Route[] = []
const seen = new Set<string>()
for (const route of routes) {
  const middleware = [...new Set(route.middleware.filter(m => m !== "CorsMiddleware"))]
  for (const token of route.method.split("|")) {
    const entry = { ...route, method: token.trim().toUpperCase(), middleware }
    const key = JSON.stringify(entry)
    if (seen.has(key)) continue
    seen.add(key)
    expanded.push(entry)
  }
}

console.log(JSON.stringify(expanded, null, 2))
