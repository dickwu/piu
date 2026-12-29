---
name: piu-backend-sync
description: >
  Analyze a backend repository and automatically import its API routes into PIU as
  projects, collections, requests, and environments via MCP tools. Use when the user
  says "sync backend", "import backend", "import API", "sync repo", "create project
  from repo", or provides a git URL with the word "analyze". Supports multiple frameworks
  (Express, FastAPI, Django, Gin, Rails, Axum, Spring, NestJS, Hono, Echo, Fiber,
  Actix, Hyperf, Laravel) with guided route extraction, data model creation, and
  version tracking. Also use when the user mentions importing routes, creating a PIU
  project from code, or converting a codebase to API documentation.
---

# PIU Backend Sync

Analyzes a backend repository, discovers API routes, and creates PIU entities (project, collections, requests, environments) via MCP. Tracks git commit SHA for incremental re-syncs.

## CLI Scripts

This skill bundles `scripts/piu.ts` and `scripts/detect.ts` (relative to this SKILL.md):

```bash
bun scripts/piu.ts <command> [args...]     # MCP client (58 MCP tools)
bun scripts/detect.ts /path/to/repo        # Framework detection → JSON
```

Run from this skill directory with Bun and Piu's MCP server enabled. Set `PIU_MCP_URL` if the server differs from `http://127.0.0.1:3333/mcp`. See [piu-mcp](../piu-mcp/SKILL.md) for the tool reference. In the Piu repository, `skills/piu-mcp` is a tracked symlink to `.agents/skills/piu-mcp`. Use `bun scripts/piu.ts --help` for the bundled CLI. Replace JSON arguments with `--stdin` or `-` to keep private values out of process lists. Batch commands read stdin and share one MCP session per invocation. For config replacements, include the last read request version as `expected_version` in `update-request` or each `batch-update-bodies` item. Reload and merge on conflict.

## Step 0: Re-Sync Detection

For previously imported projects, check if the repo has changed:

```bash
# Check if project exists
bun scripts/piu.ts list-projects

# Compare commits
bun scripts/piu.ts diff-sync PROJECT_ID /path/to/repo
```

| Scenario | Action |
|----------|--------|
| `Up to date at commit …` after a verified import | Skip, report "already synced" |
| Changes but no route files | Check dependencies and schemas before advancing metadata |
| Route files changed | Incremental sync (re-scan changed files) |
| No previous import | Full import (Step 1) |

Use a full sync if no commit is recorded or history is unavailable. A shallow clone may need more history. For incremental sync, get the current PIU state and compare:
```bash
bun scripts/piu.ts api-surface PROJECT_ID
# Then re-extract changed routes and create/update/flag as needed
bun scripts/piu.ts update-project '{"project_id":"...","source_commit_id":"NEW_COMMIT"}'
```

## Step 1: Clone & Detect Framework

```bash
# Remote repo
SYNC_TMP=$(mktemp -d /tmp/piu-sync-XXXXXX)
git clone --depth 1 <url> "$SYNC_TMP/repo"
REPO="$SYNC_TMP/repo"

# Or local repo
REPO=/path/to/repo

COMMIT=$(git -C "$REPO" rev-parse HEAD)
DETECT=$(bun scripts/detect.ts "$REPO")
# Returns: {"framework":"express","port":3000,"router_files":["routes/api.js"]}
```

Supported frameworks: Hyperf, Laravel, Express, Fastify, NestJS, Hono, FastAPI, Django, Flask, Gin, Echo, Fiber, Axum, Actix, Rails, Spring.

## Step 2: Route Extraction

For Hyperf follow [piu-hyperf-sync](../piu-hyperf-sync/SKILL.md) for isolated extraction and `import_hyperf_scan`. The detector suggests a port and candidate files. Verify both against the target service.

Read each router file detected in Step 1 and extract routes by framework pattern:

| Framework | Pattern |
|-----------|---------|
| **Express** | `app.get(`, `router.post(`, `Router()` |
| **NestJS** | `@Get(`, `@Post(`, `@Controller('prefix')` |
| **FastAPI** | `@app.get("/path")`, `@router.post("/path")` |
| **Django** | `urlpatterns` in `urls.py` |
| **Gin/Echo/Fiber** | `.GET("/path"`, `.POST(`, `.Group("/prefix")` |
| **Axum** | `.route("/path", get(handler))`, `Router::new()` |
| **Spring** | `@GetMapping`, `@PostMapping`, `@RequestMapping` |
| **Hyperf/Laravel** | `Router::addGroup`, `Route::get`, FormRequest classes |
| **Rails** | `resources`, `get`, `post` in `config/routes.rb` |

For each route: extract HTTP method, URL path, handler name, group/prefix.

## Step 3: Create PIU Entities

### 3a. Project + Environment

```bash
bun scripts/piu.ts create-project '{"name":"PROJECT_NAME","description":"Imported from <url>","source_repo_url":"<url>","backend_type":"FRAMEWORK"}'
# → returns {"id": "PROJECT_ID", ...}

bun scripts/piu.ts create-env '{"project_id":"PROJECT_ID","name":"Development","host":"http://localhost:PORT"}'
```

### 3b. Collections (batch)

```bash
cat <<'EOF' | bun scripts/piu.ts batch-collections
[
  {"project_id":"PROJECT_ID","name":"Users","path_prefix":"/users","description":"User management","source_commit_id":"COMMIT"},
  {"project_id":"PROJECT_ID","name":"Auth","path_prefix":"/auth","description":"Authentication","source_commit_id":"COMMIT"}
]
EOF
```

### 3c. Requests (batch)

For large imports, write one JSON file per collection:

```bash
cat /tmp/piu-routes/users.json | bun scripts/piu.ts batch-requests
```

Format: `[{"collection_id":"...","name":"List Users","method":"GET","url":"/list","source_commit_id":"COMMIT","description":"..."}]`

`batch-requests` normalizes path parameters and skips existing name, method and URL matches within the collection. It continues after item errors, writes details to stderr, reports `total/created/skipped/failed` and exits nonzero on failures. Use `update-request` for changed configurations. Collection creation and config updates stop on MCP errors. Earlier successes remain. Inspect IDs before retrying.

On an existing environment, read `get-vars` first. `set-vars` removes omitted keys. Use `update-variable` for a single existing variable.

### 3d. Environment Setup

```bash
bun scripts/piu.ts set-vars --stdin < protected-variables.json
bun scripts/piu.ts activate-env '{"environment_id":"ENV_ID","project_id":"PROJECT_ID"}'
```

## Step 4: Model Extraction

After creating requests, extract data models from controller schemas.

### Shared base models

Create reusable models first. Field descriptions default to an empty string. Use `ref_model_key` to reference an existing unique project scan key. `batch-links` skips occupied slots by default. Use `--overwrite` only for reviewed replacements. Both `batch-models` and `batch-links` can partially succeed. Check the `errors` array and nonzero exit status before continuing.

```bash
cat <<'EOF' | bun scripts/piu.ts batch-models
{
  "project_id": "PROJECT_ID",
  "models": [
    {"name":"PaginationParams","description":"Common pagination","fields":[{"name":"page","field_type":"integer","required":false,"example":"1"},{"name":"per_page","field_type":"integer","required":false,"example":"20"}]},
    {"name":"ApiResponse","description":"Standard wrapper","fields":[{"name":"code","field_type":"integer","required":true,"example":"0"},{"name":"message","field_type":"string","required":true,"example":"success"},{"name":"data","field_type":"object","required":false}]}
  ]
}
EOF
```

### Per-endpoint models

For each collection, read controller source and extract request/response schemas:

| Framework | Request Schema Source | Response Schema Source |
|-----------|---------------------|----------------------|
| **Hyperf/Laravel** | `$request->input()`, `rules()`, FormRequest | `return $this->response()`, Resource classes |
| **Express/NestJS** | DTO classes, Zod schemas, `req.body` | `res.json()` return types |
| **FastAPI** | Pydantic model type hints | Return type annotations |
| **Go** | Struct tags `json:"field" binding:"required"` | Return struct types |
| **Spring** | `@RequestBody` DTO classes | Response entity types |
| **Axum** | `Json<T>`, `Query<T>` extractor types | Serde structs |

### Link models to requests

```bash
cat <<'EOF' | bun scripts/piu.ts batch-links
[
  {"request_id":"REQ_ID","model_type":"request","model_id":"MODEL_ID"},
  {"request_id":"REQ_ID","model_type":"response","model_id":"RESP_MODEL_ID"}
]
EOF
```

## Step 5: API Documentation

Every request description should be a complete markdown document:

````markdown
## POST /auth/login

Authenticate user credentials and return a JWT token.

### Parameters

| Field | Type | Required | Description | Example |
|-------|------|----------|-------------|---------|
| username | string | Yes | Login name | `admin` |
| password | string | Yes | User password | `secret123` |

### Request Body

```json
{"username": "admin", "password": "secret123"}
```

### Response

Returns `{code: 0, data: {token: "...", expires_in: 3600}}`.

### Notes

- Rate limited to 5 attempts per minute
- See also: POST /auth/refresh
````

Prepare `updates.json` as an array of objects with `request_id` and the complete `config` including the revised description. Preserve auth, headers, parameters, body and model links.
```bash
cat updates.json | bun scripts/piu.ts batch-update-bodies
```

## Step 6: Verification

Before comparing auth, drop null fields from both objects and ignore absent fields. Preserve empty strings and all supplied values.

For a local macOS restart check, run `bash scripts/restart-piu.sh` or follow these steps manually.

1. Quit Piu gracefully once with **Piu → Quit Piu** (⌘Q).
2. Poll `pgrep -x Piu` every second for up to 30 seconds. Proceed only when it returns 1 (no matches). Abort on timeout or a polling error.
3. Run `open -a Piu`. Wait up to 30 seconds for a successful MCP `initialize` response from `http://127.0.0.1:3333/mcp`.
4. If launch fails or MCP times out, wait two seconds, run `open -a Piu` once more without quitting again, and repeat the MCP wait. If the retry fails, stop and keep the previous checkpoint.

On success, reconnect with a fresh session and repeat readback.

```bash
# Project overview
bun scripts/piu.ts overview PROJECT_ID

# Collection counts
bun scripts/piu.ts tree PROJECT_ID

# Only when authorized. Sends real GET requests and may run hooks.
bun scripts/piu.ts verify PROJECT_ID

# Model visualization
bun scripts/piu.ts model-mermaid PROJECT_ID

# Sync status
bun scripts/piu.ts sync-status PROJECT_ID

# Changelog audit
bun scripts/piu.ts changelog '{"entity_type":"project","entity_id":"PROJECT_ID","limit":20}'

# Search for specific endpoints
bun scripts/piu.ts search PROJECT_ID "/login" POST

# API surface summary
bun scripts/piu.ts api-surface PROJECT_ID
```

## Step 7: Cleanup & Report

```bash
if [ -n "${SYNC_TMP:-}" ]; then rm -rf "$SYNC_TMP"; fi  # Only for this run’s clone
```

Print summary:
```
## Backend Sync Complete

**Repository:** <url>
**Commit:** <short_sha>
**Framework:** <detected>
**Project ID:** <id>

### Created:
- 1 project, 1 environment
- <N> collections, <M> requests
- <X> models linked to <Y> requests

### Methods: GET: N | POST: N | PUT: N | DELETE: N
```

## Notes

- Always use `search` before creating to avoid duplicates on re-sync
- Set `source_commit_id` on verified collections and requests, then advance the project commit after successful reconciliation. `get_sync_status` compares these commits, including root requests. Check `summary.is_synced` for exact alignment. Only a verified ancestor counts as stale. Missing and different commits without verified ancestry are reported separately.
- One collection per router/controller/blueprint, not one flat list
- For monorepo structures, ask which service to import
- Prefer reading route definitions over OpenAPI/Swagger specs (those can be outdated)
- For re-syncs, run `diff-sync` first to avoid full re-imports
- Use `api-surface` for a quick summary of all endpoints
- Use `find-related` to explore entity relationships
