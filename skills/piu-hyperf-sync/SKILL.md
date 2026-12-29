---
name: piu-hyperf-sync
description: >
  Import or refresh a Hyperf PHP API in Piu. Extract routes in an isolated
  copy, inspect controllers and models, create requests, and merge a Hyperf
  scan into existing requests. Use when backend detection reports Hyperf.
---

# Piu Hyperf sync

See the [sync appendix](references/appendix.md) for grouping, model reuse, endpoint documentation, incremental invalidation and checkpoint recovery.

**Redact before output.** Never print raw source excerpts containing credentials, API keys or tokens to a transcript, terminal, tool response or log. This includes hard-coded third-party keys in ordinary PHP files, errors and diffs. Inspect and filter locally before any output reaches the agent. Return only allowlisted metadata, sanitized shapes, file paths and line numbers. Disable shell tracing and verbose logging. Keep MCP responses private, use stdin for private payloads, and use placeholders in Piu examples. If safe filtering is unavailable, stop and report the affected path without its contents.

## Phase 1. Extract a reproducible route list

Start in this skill directory. Use Bash, Git, Bun, PHP with the application's extensions, Composer and a running Piu MCP server. The parser is `scripts/parse-routes.ts` and the shared CLI is `../piu-backend-sync/scripts/piu.ts`. Set `TARGET` to the absolute path of the Hyperf repository.

Hyperf can regenerate `runtime/container` even during route discovery. Always boot a clean temporary copy, including for pre-flight checks and incremental runs. When local work exists, report that the export uses committed HEAD and excludes staged, unstaged and untracked changes. Keep dependencies, configuration, generated files and snapshots independent of the original checkout. Never link the original runtime or vendor directory into the copy. Check for absolute paths and symlinks back to the checkout before booting.

### Safe export and offline discovery

Use a trusted local container image with PHP, Composer, required extensions and a credential-free, prefilled Composer cache in `/opt/composer-cache`. Set `IMAGE` to its pinned digest. The **example allowlist is intentionally incomplete**. Extend it with exact reviewed paths for this application's bootstrap, routes, controllers and dependencies. Review the pinned blobs privately for embedded secrets, credential-bearing URLs, path repositories, unsafe bootstrap code and absolute paths. Exclude secrets, all `.env*` files, auth files, private keys, vendor and runtime. If necessary, provide a separately reviewed synthetic replacement in the copy. Never copy live credentials. Do not export whole directories or mount the checkout, host HOME or sockets.

```bash
set -euo pipefail
set +x
umask 077
SKILL_DIR=$(pwd -P)
piu() { bun "$SKILL_DIR/../piu-backend-sync/scripts/piu.ts" "$@"; }
COMMIT=$(git -C "$TARGET" rev-parse --verify 'HEAD^{commit}')
WORK=$(mktemp -d)
REPO="$WORK/source"
mkdir "$REPO"
allow=(composer.json composer.lock bin/hyperf.php config/routes.php app/Controller/UserController.php)
for path in "${allow[@]}"; do
  case "/$path/" in
    */.env*|*/auth.json/*|*/vendor/*|*/runtime/*|*/../*|*//*|*.pem/*|*.key/*) exit 1 ;;
  esac
  mode=$(git -C "$TARGET" ls-tree "$COMMIT" -- "$path" | cut -d' ' -f1)
  [[ "$mode" == 100644 || "$mode" == 100755 ]] || exit 1
  mkdir -p "$REPO/$(dirname "$path")"
  git -C "$TARGET" cat-file blob "$COMMIT:$path" > "$REPO/$path"
done
```

Run dependency installation and route discovery with networking disabled. Keep Piu calls on the host, outside this sandbox. Do not stream bootstrap diagnostics into logs. On failure, report only the failed stage and inspect missing dependencies or extensions privately. Never enable network access or fall back to the live checkout.

```bash
docker run --rm --pull=never --network none --log-driver none \
  --user "$(id -u):$(id -g)" -v "$REPO:/work" -w /work \
  -e HOME=/tmp/home -e COMPOSER_HOME=/tmp/composer -e COMPOSER_CACHE_DIR=/tmp/cache \
  -e COMPOSER_DISABLE_NETWORK=1 --entrypoint sh "$IMAGE" -ec '
    mkdir -p "$HOME" "$COMPOSER_HOME" "$COMPOSER_CACHE_DIR"
    cp -R /opt/composer-cache/. "$COMPOSER_CACHE_DIR/"
    composer install --no-scripts --no-plugins --no-interaction >/dev/null 2>&1 ||
      { echo "Offline install failed" >&2; exit 1; }
    php bin/hyperf.php describe:routes 2>/dev/null ||
      { echo "Route extraction failed" >&2; exit 1; }
  ' | bun "$SKILL_DIR/scripts/parse-routes.ts" > "$WORK/routes.json"
```

The parser requires a fixed-width Server, Method, URI, Action, Middleware table, combines middleware continuations, drops `CorsMiddleware`, splits pipe-separated methods and keeps the first occurrence of each identical normalized row. Stop on a nonzero pipeline exit, malformed or empty output. Check the structured inventory before writing anything.

```json
[{"server":"http","method":"GET","uri":"/users/{id}","action":"App\\Controller\\UserController::show","middleware":["AuthToken"]}]
```

This array is route inventory only. Build request batches and a separate scan document below. Check server names and middleware implementations before selecting the host and auth for each request. Do not infer a token scheme from a class name alone.

## Phase 2: Controller Analysis

For each unique controller file referenced by routes, read the PHP source and extract validation rules, undocumented inputs, response shapes, and side effects.

### Step 2.1 — Identify controller files

From the route JSON, extract unique controller file paths:

```
action: "App\\Controller\\User\\UserTaskController::create"
  -> file: app/Controller/User/UserTaskController.php
  -> method: create
```

Check Composer autoload mappings. For this example replace `App\\` with `app/`, replace `\\` with `/`, append `.php`, strip `::method`.

Group routes by controller file to minimize file reads.

### Step 2.2 — Read and analyze each controller

Analyze each mapped method in context using the redacted local inspection rules above.

#### 2.2a — Extract validation rules

Look for `$this->validation([...])` calls within each method. The rules array uses Laravel validation syntax:

```php
$this->validation([
    'title'       => 'required|string|max:200',
    'assignee_id' => 'nullable|integer',
    'priority'    => 'nullable|integer|in:1,2,3,4',
    'due_date'    => 'nullable|date_format:Y-m-d H:i:s',
    'label_ids'   => 'nullable|array',
    'label_ids.*' => 'integer',
]);
```

Parse each rule string into a PIU model field:

| Laravel Rule | PIU field_type | required | description notes |
|---|---|---|---|
| `required` | — | `true` | — |
| `nullable` | — | `false` | — |
| `string` | `string` | — | — |
| `integer` | `integer` | — | — |
| `numeric` | `number` | — | — |
| `boolean` | `boolean` | — | — |
| `array` | `array` | — | Check `field.*` rule for element type |
| `date` | `date` | — | — |
| `date_format:F` | `datetime` | — | Add "format: F" to description |
| `email` | `string` | — | Add "email format" to description |
| `url` | `string` | — | Add "URL format" to description |
| `in:a,b,c` | (base type) | — | Add "enum: a,b,c" to description |
| `max:N` | — | — | Add "max: N" to description |
| `min:N` | — | — | Add "min: N" to description |
| `file` / `image` | `file` | — | Body type becomes `multipart` |
| `json` | `object` | — | — |

If no `required` or `nullable` is specified, default to `required: false`.

Build a request model named `{ControllerShortName}{Method}Request` (e.g., `UserTaskCreateRequest`).

#### 2.2b — Extract undocumented inputs

Search the method body for `$this->request->input('field')` or `$this->request->input('field', default)` calls where `'field'` does NOT appear in the validation rules array.

Add these as fields in the request model with `documented: false` in the description. Example:
```
{name: "keyword", field_type: "string", required: false, description: "Undocumented — found via $this->request->input()"}
```

Also check for:
- `$this->request->all()` — means the endpoint accepts arbitrary fields
- `(int) $this->request->input('field')` — the cast reveals the type

#### 2.2c — Extract response shape

Trace what `successResponse()` or `$this->response->json()` receives. Common patterns in this codebase:

1. **Direct model**: `successResponse($model->toArray())`
   -> Response model = the Eloquent model's serialized form (see Phase 3)

2. **Eager-loaded model**: `$model->load(['creator:id,first_name,last_name'])->toArray()`
   -> Response includes nested relation subsets

3. **Query select**: `User::query()->select(['id', 'name', 'email'])->get()`
   -> Response model = subset of fields

4. **Manual array**: `successResponse(['token' => $token, 'expires_in' => 3600])`
   -> Inline response model with explicit fields

5. **Collection map**: `$items->map(fn($i) => ['id' => $i->id, 'name' => $i->name])`
   -> Response model = array of mapped objects

6. **Paginated**: Methods using `->paginate()` or manual `page`/`per_page` logic
   -> Response wraps data in pagination metadata

Verify the actual wrapper in the response helper. A common example is
```json
{"code": 1, "message": "OK", "data": {"id": 42}}
```

Build a response model named `{ControllerShortName}{Method}Response`.

#### 2.2d — Extract side effects

Search each method body for:

| Pattern | Side Effect |
|---------|-------------|
| `Helper::redisNotice()` or `->publish(` on Redis notice pool | Triggers notification via Redis pub/sub |
| `Helper::redisChat()` or `->publish(` on Redis chat pool | Triggers chat event via Redis pub/sub |
| `$this->push(` or `dispatch(` or `AsyncQueue` | Queues async job |
| `EventDispatcherInterface` or `$this->eventDispatcher->dispatch(` | Fires domain event |
| `AuditLogger::` or `AuditLog::create(` | Creates audit log entry |
| `EmailSender::` | Sends email notification |

Record these as a list of strings for inclusion in the endpoint documentation.

#### 2.2e — Record method line ranges

For each method analyzed, record the start and end line numbers for future method-level hashing:

```json
{
  "create": {"line_start": 45, "line_end": 120},
  "list": {"line_start": 122, "line_end": 180}
}
```

Use the `public function methodName(` signature as the start marker and the next `public function` or end of class as the end marker.

---

## Phase 3: Model Extraction

For each Eloquent model referenced by controllers, read the PHP source and extract schema information.

### Step 3.1 — Identify model files

From Phase 2's controller analysis, collect all model class references. Common patterns:

```php
use App\Model\User;           -> app/Model/User.php
use App\Model\Task;           -> app/Model/Task.php
$query = Task::query();       -> app/Model/Task.php
new User()                    -> app/Model/User.php
```

Also check `use` statements at the top of each controller file.

### Step 3.2 — Read and extract model schema

For each model file, extract:

**Table name:**
```php
protected ?string $table = 'tasks';
```
If omitted, verify the effective table against the project’s model base class and migrations.

**Fillable fields:**
```php
protected array $fillable = ['title', 'description', 'assignee_id', 'priority', ...];
```
These allow mass assignment. Confirm actual request inputs against the controller.

**Casts:**
```php
protected array $casts = [
    'id' => 'integer',
    'status' => 'integer',
    'created_at' => 'datetime',
];
```
Map to PIU field types:
- `integer` / `int` -> `integer`
- `float` / `double` / `decimal` -> `number`
- `boolean` / `bool` -> `boolean`
- `datetime` / `date` -> `datetime` / `date`
- `array` / `json` -> `object`
- `string` -> `string`

**Hidden fields:**
```php
protected array $hidden = ['password', 'pin_pass'];
```
These are EXCLUDED from `toArray()` output — do NOT include in response models.

**Appended attributes:**
```php
protected array $appends = ['name'];
```
These are VIRTUAL computed fields added to `toArray()` output. Find the accessor method:
```php
public function getNameAttribute(): ?string { ... }
// or PHP 8.1+ attribute syntax:
#[Attribute] public function name(): Attribute { ... }
```
Include in response models with the computed type.

**Relations:**
```php
public function creator(): BelongsTo { return $this->belongsTo(User::class, 'creator_id'); }
public function assignees(): HasMany { return $this->hasMany(TaskAssignee::class); }
public function labels(): BelongsToMany { return $this->belongsToMany(TaskLabel::class, 'task_label_relations'); }
```

Map relation types:
| PHP Relation | PIU Representation |
|---|---|
| `BelongsTo` | Single nested object (e.g., `creator: {id, name}`) |
| `HasMany` | Array of nested objects (e.g., `comments: [{id, text}]`) |
| `BelongsToMany` | Array of nested objects (e.g., `labels: [{id, name}]`) |
| `HasOne` | Single nested object |

**toArray() overrides:**
If the model overrides `toArray()`, the response shape may differ from the raw fields. Read the override to understand transformations:
```php
public function toArray(): array {
    $data = parent::toArray();
    if ($this->relationLoaded('sublocation') && $this->sublocation) {
        $data['sublocation'] = ['id' => $this->sublocation->id, 'name' => $this->sublocation->value];
    }
    return $data;
}
```

## Phase 4. Reconcile Piu requests first

**Executor limits.** Piu sends only GET, POST, PUT, DELETE, PATCH, OPTIONS and HEAD. It sends bodies only for POST, PUT and PATCH. Multipart files are not sent. Document file inputs and unsupported methods, and mark them untested.

Use `piu list-projects` and `piu get-project PROJECT_ID` to identify the service. Reuse existing environments and collections. For a new service, substitute the real repository URL, IDs, verified host and revision in these examples. Save the project commit only after successful reconciliation.

```bash
piu create-project '{"name":"Users API","source_repo_url":"REPO_URL","backend_type":"hyperf"}'
piu create-env '{"project_id":"PROJECT_ID","name":"Development","host":"http://localhost:9501"}'
piu activate-env '{"project_id":"PROJECT_ID","environment_id":"ENV_ID"}'
piu list-collections PROJECT_ID
piu api-surface PROJECT_ID
piu create-collection '{"project_id":"PROJECT_ID","name":"Users","path_prefix":"/users","source_commit_id":"COMMIT"}'
piu batch-requests <<'JSON'
[{"collection_id":"COLLECTION_ID","name":"Show user","method":"GET","url":"/{id}","source_commit_id":"COMMIT","description":"Return a user by ID.","auth":{"type":"none"}}]
JSON
```

Split the full URI between the collection prefix and request URL exactly once. Preserve separate methods and per-route auth. Document parameters, example bodies, observed responses, failures and side effects. Reuse controller analysis across routes. Flag closures and unresolved shapes. Inspect the actual serialized output including `toArray()` overrides.

`batch-requests` calls `list_requests` and `create_request`. It converts single-braced parameters to double braces, skips a matching name, uppercase method and normalized URL within a collection, and continues after individual failures. Read stderr and the `total`, `created`, `skipped` and `failed` counts. Failures set a nonzero exit status. Check earlier successful writes separately. A skip does not refresh config or metadata. For changes use `get-request` and `update-request --stdin` with the full merged config, preserving model IDs and custom fields. Pass the version read as `expected_version` and reload before merging a conflict. Review renames and removals explicitly.

Use `get-vars` before `set-vars` because omitted keys are deleted. For a single existing variable use `update-variable`. After login requests and target variables exist, inspect `list-hooks` before using `create-hook` (`create_hook`) with the environment, source request, selector and target variable IDs. Never put live tokens in snapshots.

## Phase 5. Import models and link existing requests

Build a complete scan from the inspected source or compatible scanner output. Use stable keys across runs, unique names, string examples and full paths. Include referenced models in the same scan. Optional `source_class`, `description`, `parent_key`, `mixin_keys` and field `ref_model_key` describe source metadata and relationships. Add `request_model_key` and/or `response_model_key` where verified.

```bash
cat > "$WORK/scan.json" <<'JSON'
{
  "scanner": "hyperf",
  "models": [
    {"key":"user","name":"User","fields":[{"name":"id","field_type":"integer","required":true,"example":"42"}]}
  ],
  "routes": [
    {"method":"GET","path":"/users/{id}","response_model_key":"user"}
  ]
}
JSON
piu import-hyperf-scan PROJECT_ID < "$WORK/scan.json"
```

The CLI sends `project_id` and the stdin text as `scan_json` to `import_hyperf_scan`. The server requires a scanner string and nonempty models. Routes are optional.

- Parsing, validation, parent/mixin cycle detection and project lookup precede writes. Invalid JSON, empty or duplicate model keys or names, blank field names or types and duplicate field names within a model fail the import. Missing references generate warnings.
- One `BEGIN IMMEDIATE` transaction covers model merges, request config links, version changes and their changelog entries. Errors inside it trigger rollback. Earlier project, environment, collection, request and hook operations are independent. After commit, relation refresh failure produces a warning and leaves the import committed.
- Models match by scan key, then by a unique same-name unkeyed model. Ambiguous matches fail. IDs are allocated before resolving forward references. Fields merge by name. Retain existing extra fields, string field descriptions and manually changed model descriptions. Scanned types, required flags and supplied examples update matching fields. Supply complete inheritance and mixin data on repeats.
- A model with unchanged merged content, metadata and relationships is skipped without a version bump. Changed models advance one version. Omitted models are not deleted.
- Linking matches uppercase method and normalized full path against existing project requests, including root requests. It joins the immediate collection prefix and URL, strips query, fragment and outer slashes, normalizes braces and splits pipe-separated scan methods. Only empty model slots are filled. Identical links are unchanged. Conflicts, unknown route keys, invalid configs and missing or ambiguous matches produce warnings. Each changed request advances once even when both links are set.
- Review `created`, `updated` and `skipped` name arrays, `warnings`, `inheritance_chains`, `mixin_links`, `field_refs` and `routes_linked`. The last counts changed requests. An identical repeat with all links in place should skip unchanged models and link zero requests.

For separate manual operations, `batch-models` (`batch_create_models`) and `batch-links` (`batch_link_models`) can partially succeed. Field descriptions are optional. Use `ref_model_key` for previously imported scan keys. Existing links are preserved by default. Review skipped links before choosing `--overwrite`. Review `errors` and the exit code. `batch-collections` and `batch-update-bodies` stop at an MCP error. Reconcile completed work before retrying any batch. The CLI accepts JSON and SSE responses and exits nonzero on transport, RPC or MCP tool errors.

## Phase 6. Verify and record progress

```bash
piu api-surface PROJECT_ID
piu request-models REQUEST_ID
piu model-graph PROJECT_ID
piu tool get_sync_status '{"project_id":"PROJECT_ID"}'
```

Compare routes and links with the source. Before comparing auth, drop null fields from both objects and ignore absent fields. Preserve empty strings and all supplied values. Run `piu verify PROJECT_ID` only when real GET calls and response hooks are appropriate. A sync status summary alone cannot establish commit ancestry, model links or durability.

1. Keep the previous project checkpoint. Reconcile every failed write and warning. Record expected counts by collection, root requests, models and linked slots, plus changed IDs, versions, description hashes and `source_commit_id` values. Check the scan report and batch totals against read-back.
2. **Fully quit and restart Piu before advancing the project sync checkpoint.** On macOS, follow these steps manually or use `bash ../piu-backend-sync/scripts/restart-piu.sh` if installed.

   1. Quit Piu gracefully once with **Piu → Quit Piu** (⌘Q).
   2. Poll `pgrep -x Piu` every second for up to 30 seconds. Proceed only when it returns 1 (no matches). Abort on timeout or a polling error.
   3. Run `open -a Piu`. Wait up to 30 seconds for a successful MCP `initialize` response from `http://127.0.0.1:3333/mcp`.
   4. If launch fails or MCP times out, wait two seconds, run `open -a Piu` once more without quitting again, and repeat the MCP wait. If the retry fails, stop and keep the previous checkpoint.

   Reconnect to the same database with a new MCP session. Repeat the checks above, enumerate requests and models, and re-read changed records by ID. Verify counts, links, descriptions, versions and revisions against the expected values. Include early and late batches and previously refreshed requests. Never print raw configs.
3. On a transaction error, missing row, reverted version, mismatch, incomplete check or unavailable restart, leave the checkpoint unchanged. Follow [recovery](references/appendix.md#checkpoint-and-recovery). Only after successful post-restart verification run `piu update-project '{"project_id":"PROJECT_ID","source_commit_id":"COMMIT"}'` with the actual commit, then re-read the project and run `piu sync-status PROJECT_ID`.

Keep the manifest outside the checkout. Report the scanned commit, counts, warnings, unresolved conflicts and verification scope. Remove the private temporary export after recording results.
