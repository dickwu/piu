#!/usr/bin/env bun
/**
 * PIU CLI — Streamable HTTP MCP client for all 58 MCP tools.
 *
 * Usage:
 *   bun piu.ts <command> [args...]
 *   bun piu.ts tool <tool_name> '<json>'       # Generic tool call
 *   cat data.json | bun piu.ts batch-requests   # Batch from stdin
 *
 * Environment:
 *   PIU_MCP_URL  Override MCP server URL (default: http://127.0.0.1:3333/mcp)
 */

const MCP_URL = Bun.env.PIU_MCP_URL ?? "http://127.0.0.1:3333/mcp"
let sid: string | null = null
let seq = 0
let session: Promise<void> | undefined

// ── MCP Transport ─────────────────────────────────────────

async function rpc(method: string, params?: unknown, id?: number) {
  const headers: Record<string, string> = {
    "Content-Type": "application/json",
    Accept: "application/json, text/event-stream",
  }
  if (sid) headers["Mcp-Session-Id"] = sid

  const payload: Record<string, unknown> = { jsonrpc: "2.0", method }
  if (params !== undefined) payload.params = params
  if (id !== undefined) payload.id = id

  const r = await fetch(MCP_URL, { method: "POST", headers, body: JSON.stringify(payload) })
  if (!r.ok) throw new Error(`MCP HTTP ${r.status}`)
  sid ??= r.headers.get("Mcp-Session-Id")
  const text = (await r.text()).trim()
  if (id === undefined) return
  const messages = text.startsWith("{") ? [text] : text.split(/\r?\n/).filter(line => line.startsWith("data:")).map(line => line.slice(5).trim())
  for (const message of messages) {
    if (!message.startsWith("{")) continue
    const response = JSON.parse(message)
    if (response.id !== id) continue
    if (response.error) throw new Error(response.error.message ?? "MCP error")
    return response
  }
  throw new Error(`Missing MCP response for ${method}`)
}

async function init() {
  seq = 1
  await rpc(
    "initialize",
    {
      protocolVersion: "2024-11-05",
      capabilities: {},
      clientInfo: { name: "piu-cli", version: "2.0" },
    },
    seq,
  )
  await rpc("notifications/initialized")
}

async function tool(name: string, args: Record<string, unknown> = {}): Promise<unknown> {
  // Stateless servers can complete initialization without returning a session ID.
  await (session ??= init())
  const r = await rpc("tools/call", { name, arguments: args }, ++seq)
  if (r?.result?.isError) throw new Error(r.result.content?.[0]?.text ?? `Failed: ${name}`)
  if (r?.result) {
    for (const c of r.result.content ?? []) {
      if (c.type === "text" && c.text) {
        try { return JSON.parse(c.text) } catch { return c.text }
      }
    }
  }
  throw new Error(`Missing tool result for ${name}`)
}

// ── Helpers ───────────────────────────────────────────────

function out(data: unknown) {
  console.log(typeof data === "string" ? data : JSON.stringify(data, null, 2))
}

function batchResult(result: unknown) {
  out(result)
  const errors = (result as { errors: unknown[] }).errors
  if (errors.length) process.exitCode = 1
}

function arg(i: number): string {
  const v = Bun.argv[i + 2]
  if (!v) { console.error(`Missing argument at position ${i}`); process.exit(1) }
  return v
}

async function jsonArg(i: number): Promise<Record<string, unknown>> {
  const value = arg(i)
  const data = value === "--stdin" || value === "-" ? await readStdin() : JSON.parse(value)
  if (!data || typeof data !== "object" || Array.isArray(data)) throw new Error("Expected a JSON object")
  return data as Record<string, unknown>
}

function stringify(val: unknown): string {
  return typeof val === "string" ? val : JSON.stringify(val)
}

async function readStdin(): Promise<unknown> {
  const input = await Bun.stdin.text()
  try { return JSON.parse(input) } catch { throw new Error("Expected valid JSON on stdin") }
}

// ── Commands ─────────────────────────────────────────────

const commands: Record<string, () => Promise<void>> = {
  // ── Project ──
  "list-projects": async () => out(await tool("list_projects")),
  "get-project": async () => out(await tool("get_project", { project_id: arg(1) })),
  "create-project": async () => out(await tool("create_project", await jsonArg(1))),
  "update-project": async () => out(await tool("update_project", await jsonArg(1))),
  "delete-project": async () => out(await tool("delete_project", { project_id: arg(1) })),

  // ── Collection ──
  "list-collections": async () => out(await tool("list_collections", { project_id: arg(1) })),
  "get-collection": async () => out(await tool("get_collection", { collection_id: arg(1) })),
  "create-collection": async () => out(await tool("create_collection", await jsonArg(1))),
  "update-collection": async () => out(await tool("update_collection", await jsonArg(1))),
  "delete-collection": async () => out(await tool("delete_collection", { collection_id: arg(1) })),

  // ── Request ──
  "list-requests": async () => out(await tool("list_requests", { collection_id: arg(1) })),
  "get-request": async () => out(await tool("get_request", { request_id: arg(1) })),
  "create-request": async () => {
    const a = await jsonArg(1)
    if (a.config && typeof a.config !== "string") a.config = JSON.stringify(a.config)
    out(await tool("create_request", a))
  },
  "update-request": async () => {
    const a = await jsonArg(1)
    if (a.config && typeof a.config !== "string") a.config = JSON.stringify(a.config)
    out(await tool("update_request", a))
  },
  "delete-request": async () => out(await tool("delete_request", { request_id: arg(1) })),
  "duplicate-request": async () => out(await tool("duplicate_request", { request_id: arg(1) })),

  // ── Environment ──
  "list-envs": async () => out(await tool("list_environments", { project_id: arg(1) })),
  "get-env": async () => out(await tool("get_environment", { environment_id: arg(1) })),
  "create-env": async () => out(await tool("create_environment", await jsonArg(1))),
  "update-env": async () => out(await tool("update_environment", await jsonArg(1))),
  "delete-env": async () => out(await tool("delete_environment", { environment_id: arg(1) })),
  "activate-env": async () => out(await tool("set_active_environment", await jsonArg(1))),
  "get-vars": async () => out(await tool("list_env_variables", { environment_id: arg(1) })),
  "set-vars": async () => out(await tool("set_env_variables", await jsonArg(1))),
  "update-variable": async () => out(await tool("update_variable", await jsonArg(1))),

  // ── Hooks ──
  "list-hooks": async () => out(await tool("list_hooks", { environment_id: arg(1) })),
  "get-hook": async () => out(await tool("get_hook", { hook_id: arg(1) })),
  "create-hook": async () => out(await tool("create_hook", await jsonArg(1))),
  "update-hook": async () => out(await tool("update_hook", await jsonArg(1))),
  "delete-hook": async () => out(await tool("delete_hook", { hook_id: arg(1) })),

  // ── Data Models ──
  "list-models": async () => out(await tool("list_models", { project_id: arg(1) })),
  "get-model": async () => out(await tool("get_model", { model_id: arg(1) })),
  "create-model": async () => {
    const a = await jsonArg(1)
    if (a.fields && typeof a.fields !== "string") a.fields = JSON.stringify(a.fields)
    if (a.mixin_model_ids && typeof a.mixin_model_ids !== "string") a.mixin_model_ids = JSON.stringify(a.mixin_model_ids)
    out(await tool("create_model", a))
  },
  "update-model": async () => {
    const a = await jsonArg(1)
    if (a.fields && typeof a.fields !== "string") a.fields = JSON.stringify(a.fields)
    out(await tool("update_model", a))
  },
  "delete-model": async () => out(await tool("delete_model", { model_id: arg(1) })),
  "generate-body": async () => out(await tool("generate_body_from_model", { model_id: arg(1) })),
  "validate": async () => {
    const a = await jsonArg(1)
    if (a.json_body) { a.response_body = a.json_body; delete a.json_body }
    out(await tool("validate_response_against_model", a))
  },
  "resolve-fields": async () => out(await tool("resolve_model_fields", { model_id: arg(1) })),

  // ── Model Relations ──
  "model-graph": async () => out(await tool("get_model_relations", { project_id: arg(1) })),
  "model-hierarchy": async () => out(await tool("get_model_hierarchy", { model_id: arg(1) })),
  "model-mermaid": async () => {
    const r = await tool("get_model_diagram", { project_id: arg(1) })
    console.log(typeof r === "string" ? r : JSON.stringify(r, null, 2))
  },

  // ── Model-Request Linking ──
  "link-model": async () => out(await tool("link_model_to_request", await jsonArg(1))),
  "unlink-model": async () => out(await tool("unlink_model_from_request", await jsonArg(1))),
  "request-models": async () => out(await tool("get_request_models", { request_id: arg(1) })),

  // ── Execution ──
  "execute": async () => out(await tool("execute_request", { request_id: arg(1) })),

  // ── Search & Discovery ──
  "search-entities": async () => out(await tool("search_entities", await jsonArg(1))),
  "find-related": async () => {
    const args: Record<string, unknown> = { entity_type: arg(1), entity_id: arg(2) }
    if (Bun.argv[5]) args.max_depth = parseInt(Bun.argv[5])
    out(await tool("find_related_entities", args))
  },
  "entity-detail": async () =>
    out(await tool("get_entity_detail", { entity_type: arg(1), entity_id: arg(2) })),
  "api-surface": async () => out(await tool("get_api_surface", { project_id: arg(1) })),
  "summary": async () => out(await tool("get_project_summary", { project_id: arg(1) })),

  // ── Sync & Changelog ──
  "changelog": async () => out(await tool("get_changelog", Bun.argv[3] ? await jsonArg(1) : {})),
  "generate-spec": async () => out(await tool("generate_openapi_spec", { project_id: arg(1) })),
  "get-spec": async () => out(await tool("get_openapi_spec", { project_id: arg(1) })),

  // ── Generic ──
  "tool": async () => out(await tool(arg(1), Bun.argv[4] ? await jsonArg(2) : {})),

  // ── Workflow: search ──
  "search": async () => {
    const surface = await tool("get_api_surface", { project_id: arg(1) }) as {
      sections: { endpoints: { name: string; path: string; method: string }[] }[]
    }
    const query = (Bun.argv[4] ?? "").toLowerCase()
    const method = Bun.argv[5]?.toUpperCase()
    const requests = surface.sections.flatMap(section => section.endpoints).filter(endpoint =>
      (!method || endpoint.method.toUpperCase() === method) &&
      [endpoint.name, endpoint.path].some(value => value.toLowerCase().includes(query)))
    out({ requests, total: requests.length })
  },

  // ── Workflow: sync-status ──
  "sync-status": async () => {
    const s = (await tool("get_sync_status", { project_id: arg(1) })) as Record<string, unknown>
    if (!s || typeof s !== "object") { out(s); return }
    const p = (s.project ?? {}) as Record<string, unknown>
    console.log(`Project:    ${p.name ?? "?"}`)
    console.log(`Repo:       ${p.source_repo_url ?? "-"}`)
    console.log(`Commit:     ${p.source_commit_id ?? "-"}`)
    if (!p.source_commit_id) console.log("No project commit recorded. Staleness cannot be determined.")
    console.log(`Framework:  ${p.backend_type ?? "-"}`)
    const summary = (s.summary ?? {}) as Record<string, unknown>
    if (summary.collection_status_counts) console.log("Collections:", JSON.stringify(summary.collection_status_counts))
    if (summary.request_status_counts) console.log("Requests:", JSON.stringify(summary.request_status_counts))
    let staleCount = 0
    for (const type of ["collections", "requests"] as const) {
      const entities = ((s[type] ?? []) as Array<Record<string, unknown>>).filter((e) => e.is_stale)
      staleCount += entities.length
      if (entities.length) {
        console.log(`\nStale ${type} (${entities.length}):`)
        for (const e of entities.slice(0, 10))
          console.log(`  - ${String(e.name ?? e.id ?? "?").slice(0, 40)}  commit: ${String(e.source_commit_id ?? "?").slice(0, 12)}`)
        if (entities.length > 10) console.log(`  ... and ${entities.length - 10} more`)
      }
    }
    console.log(`\nTotal stale: ${staleCount}`)
  },

  // ── Workflow: tree ──
  "tree": async () => {
    const data = (await tool("get_project_overview", { project_id: arg(1) })) as Record<string, unknown>
    if (!data || typeof data !== "object") { out(data); return }
    const p = (data.project ?? {}) as Record<string, unknown>
    console.log(`Project: ${p.name ?? "?"}`)
    console.log(`Backend: ${p.backend_type ?? "-"}`)
    console.log(`Commit:  ${String(p.source_commit_id ?? "-").slice(0, 12)}`)
    const envs = (data.environments ?? []) as Array<Record<string, unknown>>
    if (envs.length) {
      console.log("\nEnvironments:")
      for (const env of envs) {
        const active = env.is_active ? " (active)" : ""
        const vars = env.variable_count ?? (env.variables as unknown[] | undefined)?.length ?? 0
        console.log(`  ${String(env.name ?? "?").padEnd(20)}  ${String(env.host ?? "-").padEnd(30)}  ${vars} vars${active}`)
      }
    }
    type Collection = { name: string; path_prefix?: string; requests: unknown[]; children: Collection[] }
    function printTree(items: Collection[], indent: string) {
      for (const col of items) {
        console.log(`${indent}${col.name}  ${col.path_prefix ?? ""}  ${col.requests.length} requests`)
        printTree(col.children, indent + "  ")
      }
    }
    console.log("\nCollections:")
    printTree(data.collection_tree as Collection[], "  ")
    const stats = data.stats as { total_requests: number; methods: Record<string, number> }
    console.log(`  Root requests: ${(data.root_requests as unknown[]).length}`)
    console.log(`  TOTAL: ${stats.total_requests} requests`)
    console.log(`  Methods: ${Object.entries(stats.methods).sort().map(([m, c]) => `${m}: ${c}`).join(" | ")}`)
  },

  // ── Workflow: overview ──
  "overview": async () => {
    const data = (await tool("get_project_overview", { project_id: arg(1) })) as Record<string, unknown>
    if (!data || typeof data !== "object") { out(data); return }
    const p = (data.project ?? {}) as Record<string, unknown>
    console.log(`Project: ${p.name ?? "?"}`)
    console.log(`Backend: ${p.backend_type ?? "-"}`)
    console.log(`Commit:  ${String(p.source_commit_id ?? "-").slice(0, 12)}`)
    const stats = data.stats as { total_requests: number; total_collections: number }
    console.log(`  TOTAL: ${stats.total_requests} requests, ${stats.total_collections} collections`)
  },

  // ── Workflow: verify ──
  "verify": async () => {
    const data = (await tool("get_project_overview", { project_id: arg(1) })) as Record<string, unknown>
    if (!data || typeof data !== "object") { out(data); return }
    type Row = Record<string, unknown>
    const results: Array<{ name: string; collection: string; status: string; ok: boolean }> = []
    const seen = new Set<string>()
    async function visit(cols: Row[]) {
      for (const col of cols) {
        const requests = (col.requests ?? []) as Row[]
        for (const req of requests.sort((a,b) => Number(a.sort_order ?? 0) - Number(b.sort_order ?? 0))) {
          let config = req.parsed_config ?? req.config ?? req
          if (typeof config === "string") config = JSON.parse(config)
          if (String((config as Row).method).toUpperCase() !== "GET") continue
          const request_id = String(req.id ?? "")
          if (!request_id || seen.has(request_id)) continue
          seen.add(request_id)
          const name = String(req.name ?? request_id)
          const collection = String(col.name ?? "Root")
          console.error(`[${seen.size}] GET ${collection} / ${name}`)
          try {
            const resp = await tool("execute_request", { request_id }) as Row
            const status = Number(resp.status ?? resp.status_code)
            const warnings = (resp.request_context as Row)?.hook_warnings
            if (Array.isArray(warnings) && warnings.length) console.error(warnings.join("\n"))
            results.push({ name, collection, status: String(status), ok: status >= 200 && status < 400 && !(Array.isArray(warnings) && warnings.length) })
          } catch (error) {
            console.error(`${name}: ${error}`)
            results.push({ name, collection, status: "error", ok: false })
          }
        }
        if (Array.isArray(col.children)) await visit(col.children)
      }
    }
    const tree = data.collection_tree ?? data.collections
    if (!Array.isArray(tree)) throw new Error("Missing collection tree")
    await visit([{ requests: data.root_requests }, ...tree])
    const ok = results.filter((r) => r.ok).length
    if (ok !== results.length) process.exitCode = 1
    console.log(`Verified ${results.length} GET requests:`)
    console.log(`  Passed: ${ok}`)
    console.log(`  Failed: ${results.length - ok}`)
    for (const r of results) console.log(`  ${r.ok ? "OK  " : "FAIL"}  ${r.status.padStart(4)}  ${r.collection.padEnd(15)}  ${r.name}`)
  },

  // ── Workflow: diff-sync ──
  "diff-sync": async () => {
    const syncData = (await tool("get_sync_status", { project_id: arg(1) })) as Record<string, unknown>
    if (!syncData || typeof syncData !== "object") { out(syncData); return }
    const project = (syncData.project ?? {}) as Record<string, unknown>
    const oldCommit = String(project.source_commit_id ?? "")
    const repoPath = arg(2)
    const headProc = Bun.spawn(["git", "-C", repoPath, "rev-parse", "HEAD"], { stdout: "pipe" })
    const newCommit = (await new Response(headProc.stdout).text()).trim()
    if (await headProc.exited !== 0) throw new Error("Cannot read repository HEAD")
    if (!oldCommit) { console.log("No previous commit. Run a full sync."); return }
    if (oldCommit === newCommit) { console.log(`Up to date at commit ${newCommit.slice(0, 12)}`); return }
    const diffProc = Bun.spawn(["git", "-C", repoPath, "diff", "--name-status", "--no-renames", oldCommit, newCommit], { stdout: "pipe" })
    const diffOutput = (await new Response(diffProc.stdout).text()).trim()
    if (await diffProc.exited !== 0) throw new Error("Cannot compare commits. Check repository history.")
    const added: string[] = [], modified: string[] = [], deleted: string[] = []
    for (const line of diffOutput.split("\n").filter(Boolean)) {
      const [st, ...rest] = line.split("\t")
      const f = rest.join("\t")
      if (st.startsWith("A")) added.push(f)
      else if (st.startsWith("M")) modified.push(f)
      else if (st.startsWith("D")) deleted.push(f)
    }
    console.log("Changes detected:")
    console.log(`  Old commit: ${oldCommit ? oldCommit.slice(0, 12) : "(none)"}`)
    console.log(`  New commit: ${newCommit.slice(0, 12)}`)
    console.log(`  Changed files: ${added.length + modified.length + deleted.length}`)
    if (added.length) console.log(`  Added:    ${added.join(", ")}`)
    if (modified.length) console.log(`  Modified: ${modified.join(", ")}`)
    if (deleted.length) console.log(`  Deleted:  ${deleted.join(", ")}`)
  },

  // ── Batch Commands (stdin) ──
  "import-hyperf-scan": async () => {
    const project_id = arg(1)
    const scan_json = await Bun.stdin.text()
    console.error("Importing Hyperf models and linking routes…")
    out(await tool("import_hyperf_scan", { project_id, scan_json }))
  },

  "batch-requests": async () => {
    const routes = (await readStdin()) as Array<Record<string, unknown>>
    const known = new Map<string, Set<string>>()
    const path = (url: string) => url.replace(/(?<!\{)\{([\w.-]+)\}(?!\})/g, "{{$1}}")
    const key = (r: Record<string, unknown>) => JSON.stringify([r.name, String(r.method).toUpperCase(), path(String(r.url))])
    let created = 0, skipped = 0, failed = 0
    for (const [index, route] of routes.entries()) {
      const label = `[${index + 1}/${routes.length}] ${route?.name ?? "?"}`
      try {
        const { collection_id, name, source_commit_id } = route
        const raw = typeof route.config === "string" ? JSON.parse(route.config) : route.config
        const input = { ...route, ...raw }
        if (typeof collection_id !== "string" || !collection_id.trim() || typeof name !== "string" || !name.trim() || typeof input.url !== "string") {
          throw new Error("Expected collection_id, name and URL path")
        }
        const config = {
          ...raw,
          method: String(input.method ?? "GET").trim().toUpperCase(),
          url: path(input.url.trim()),
          headers: input.headers ?? [], params: input.params ?? [],
          body: input.body ?? { type: "json", content: "" },
          auth: input.auth ?? { type: "none" }, description: input.description ?? "",
          requestModelId: input.requestModelId, responseModelId: input.responseModelId,
        }
        let keys = known.get(collection_id)
        if (!keys) {
          const { requests } = await tool("list_requests", { collection_id }) as { requests: Record<string, unknown>[] }
          keys = new Set(requests.map(key))
          known.set(collection_id, keys)
        }
        const identity = key({ name, ...config })
        if (keys.has(identity)) {
          skipped++
          console.error(`${label}: skipped existing request`)
          continue
        }
        const result = await tool("create_request", { collection_id, name, source_commit_id, config: JSON.stringify(config) }) as { id?: string }
        if (!result?.id) throw new Error("Missing created request ID")
        keys.add(identity)
        created++
        console.error(`${label}: created`)
      } catch (error) {
        failed++
        console.error(`${label}: ${error}`)
      }
    }
    if (failed) process.exitCode = 1
    out({ total: routes.length, created, skipped, failed })
  },

  "batch-collections": async () => {
    const cols = (await readStdin()) as Array<Record<string, unknown>>
    const results: Array<Record<string, unknown>> = []
    for (const col of cols) {
      const r = (await tool("create_collection", col)) as Record<string, unknown> | null
      const cid = r?.id ?? "?"
      results.push({ name: col.name ?? "?", id: cid, ok: !!r })
      console.error(`  ${r ? "OK" : "FAIL"}: ${col.name ?? "?"} => ${cid}`)
    }
    out({ total: cols.length, created: results.filter((r) => r.ok).length, collections: results })
  },

  "batch-update-bodies": async () => {
    const updates = (await readStdin()) as Array<Record<string, unknown>>
    let ok = 0
    for (const upd of updates) {
      const r = await tool("update_request", { request_id: upd.request_id, config: stringify(upd.config), expected_version: upd.expected_version })
      if (r) ok++
      console.error(`  ${r ? "OK" : "FAIL"}: ${upd.name ?? String(upd.request_id).slice(0, 12)}`)
    }
    out({ total: updates.length, updated: ok })
  },

  "batch-models": async () => {
    const data = (await readStdin()) as Record<string, unknown>
    const models = (data.models as Record<string, unknown>[]).map(model => ({
      ...model,
      fields: stringify(model.fields),
      mixin_model_ids: stringify(model.mixin_model_ids),
    }))
    batchResult(await tool("batch_create_models", { project_id: data.project_id, models: JSON.stringify(models) }))
  },

  "batch-links": async () => {
    const links = await readStdin()
    const overwrite = Bun.argv.slice(3).includes("--overwrite")
    batchResult(await tool("batch_link_models", { links: JSON.stringify(links), overwrite }))
  },
}

// ── Main ─────────────────────────────────────────────────

const cmd = Bun.argv[2]

if (!cmd || cmd === "-h" || cmd === "--help" || cmd === "help") {
  console.log(`PIU CLI — MCP client for 58 MCP tools (Bun runtime)

Usage: bun piu.ts <command> [args...]
  Replace any JSON argument with --stdin or - to read it privately from stdin.
  Batch commands always read stdin. Use batch-links --overwrite to replace existing links.

Commands:
  Project:     list-projects, get-project, create-project, update-project, delete-project
  Collection:  list-collections, get-collection, create-collection, update-collection, delete-collection
  Request:     list-requests, get-request, create-request, update-request, delete-request, duplicate-request
  Environment: list-envs, get-env, create-env, update-env, delete-env, activate-env, get-vars, set-vars, update-variable
  Hooks:       list-hooks, get-hook, create-hook, update-hook, delete-hook
  Model:       list-models, get-model, create-model, update-model, delete-model, generate-body, validate, resolve-fields
  Relations:   model-graph, model-hierarchy, model-mermaid, link-model, unlink-model, request-models
  Execution:   execute
  Search:      search, search-entities, find-related, entity-detail, api-surface, summary
  Sync:        sync-status, changelog, diff-sync
  OpenAPI:     generate-spec, get-spec
  Import:      import-hyperf-scan <project_id> < scan.json
  Batch:       batch-requests, batch-collections, batch-update-bodies, batch-models, batch-links
  Workflow:    tree, overview, verify
  Generic:     tool <name> '<json>'

Environment:  PIU_MCP_URL  Override server URL (default: http://127.0.0.1:3333/mcp)`)
  process.exit(0)
}

const handler = commands[cmd]
if (!handler) {
  console.error(`Unknown command: ${cmd}\nRun with --help for usage.`)
  process.exit(1)
}

try { await handler() } catch (error) {
  console.error(String(error))
  process.exitCode = 1
}
