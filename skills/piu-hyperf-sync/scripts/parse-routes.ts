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
const lines = stripVTControlCharacters(input).split(/\r?\n/).map(line => line.trimStart())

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

// Find the first separator line to derive column positions
const separatorLine = lines.find((l) => /^\+(?:-+\+){5,}\s*$/.test(l))
if (!separatorLine) {
  console.error("Expected a Hyperf describe:routes table with five columns")
  process.exit(1)
}
const boundaries = parseColumnBoundaries(separatorLine)

const routes: Route[] = []
let current: Route | null = null

for (const line of lines) {
  // Skip separator lines and empty lines
  if (line.startsWith("+") || line.trim() === "") continue

  // Must be a data row starting with |
  if (!line.startsWith("|")) continue

  const cells = extractCells(line, boundaries)
  if (cells.length < 5) continue

  const [server, method, uri, action, mw] = cells

  // Skip header row
  if (server === "Server") continue

  if (server !== "") {
    // New route row — server column is populated
    current = {
      server,
      method,
      uri,
      action,
      middleware: mw ? [mw.split("\\").pop() ?? mw] : [],
    }
    routes.push(current)
  } else if (current && mw) {
    // Continuation row — only middleware column has content
    current.middleware.push(mw.split("\\").pop() ?? mw)
  }
}

// Keep middleware order while removing repeated/global entries.
const expanded: Route[] = []
for (const route of routes) {
  const middleware = [...new Set(route.middleware.filter(m => m && m !== "CorsMiddleware"))]
  const methods = new Set(route.method.split("|").map(m => m.trim().toUpperCase()).filter(Boolean))
  for (const method of methods) {
    expanded.push({ ...route, method, middleware })
  }
}

console.log(JSON.stringify(expanded, null, 2))
