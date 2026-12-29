# Hyperf sync appendix

Use the [isolated export and redaction rules](../SKILL.md) on every run. The section numbers below refer to the original workflow.

## Grouping and normalization (1.2–1.4)

1. Split methods, uppercase them and keep the server in the route identity. Normalize paths consistently for matching. Strip the query and fragment, trim outer slashes, and compare `{id}` and `{{id}}` as the same parameter. Preserve case, parameter names, interior segments, constraints and the original route for review. Flag collisions, including routes differing only by server when the importer matches method and path. Do not silently merge distinct actions.
2. Group by the first stable segment. Reuse the collection ID and its immediate prefix. For example, `/user/task/{id}` belongs to User with prefix `/user` and URL `/task/{{id}}`. Use Admin for `/admin`, Public for `/public`, and Root with an empty prefix for `/` or ungrouped paths such as `/tool`. Check the reconstructed URI once. Keep hosts in environments.
3. Inspect global, group and route middleware, including exemptions, in execution order. Trace how each reads credentials. Use `none` for confirmed public access, `bearer` for a verified Bearer scheme, `basic` for HTTP Basic and `{"type":"api_key","header_name":"X-Api-Key","header_value":"{{service_key}}"}` for a raw header. Use separate variables for distinct roles. Preserve all required headers. Flag ambiguous or unsupported combinations.
4. Save a sanitized JSON snapshot keyed by server, method and normalized full path with action and ordered middleware. Sort by identity for deterministic comparison. Keep conflicting entries for review. Exclude raw console output, credentials, example bodies and environment values.

## Model reuse and relationships (3.3–3.4)

| Layer | How to build and reuse it |
| --- | --- |
| Common | Use `ApiResponse` only for a verified common envelope, e.g. integer code, string message and endpoint-specific data. Share `PaginationParams` for identical page and per-page rules. |
| Entity | Derive `TaskModel` from the serialized entity. Check casts, hidden and appended attributes, accessors, eager loads and overrides. Exclude hidden fields. |
| Input | Combine validation and actual input reads in `UserTaskCreateRequest`. Mark inferred fields, defaults, nullable values, enums, formats and nested array element rules. |
| Output | Build `UserTaskCreateResponse` from the exact selected fields, transforms, wrapper, pagination and error branches. Reuse a model across routes only when the contract and meaning match. |

Keep stable scan keys independent of display names. Map keys to Piu IDs. Use `parent_key` for inheritance and `mixin_keys` for shared fields when the source warrants them. Use `ref_model_key` for a nested entity and document object versus array cardinality. If only `creator.id` and `creator.name` are returned, reference a projection with just those fields. Include referenced models in the scan, verify resolved IDs and inspect cycles or missing references. Keep manual descriptions and extra fields during merges.

## Endpoint documentation (5.1–5.3)

Use a short Markdown description per request. For example, a verified public endpoint might read

> **GET /user/tasks** lists visible tasks. Public access.
>
> **Query** — optional integer `page`, minimum 1, default 1. Example `?page=1`.
>
> **Success** — HTTP 200, `{"data":[{"id":15,"title":"Review draft"}],"page":1}`.
>
> **Errors** — HTTP 422 for invalid page.
>
> **Related** — GET /user/tasks/{id} returns one task.

Include the actual auth scheme and role, path/query/header/body location, type, requiredness, constraints and a synthetic example per input. Use plausible IDs, `user@example.com`, valid enum choices, formatted dates, booleans and arrays such as `[1,3]`. Show only returned relation fields. Describe pagination, failures, jobs, notifications, audit events and related routes when present. Distinguish source-derived examples from observed results. Never include live payloads or credentials.

Read the latest editable config privately, merge the description and preserve auth placeholders, body, headers, parameters, custom fields and model IDs. Never write a masked or resolved display view back into config. For description-only changes send small groups (start with 20) of `{request_id, name, expected_version, config}` containing the version read and complete merged configs to `piu batch-update-bodies` via stdin. Use `piu update-request --stdin` for revision changes. Stop on conflicts and re-read before retrying. Count nonblank descriptions across all in-scope IDs and spot-check each group, auth scheme and response variant.

## Incremental invalidation (6.0–6.5)

0. Check the repository identity, project ID, saved manifest version, previous commit, extraction settings and Piu state. Verify the base commit is available and an ancestor of the target. Missing history, divergent revisions, incomplete dependency data or an interrupted run require broader reconciliation. A matching HEAD or a list of changed paths alone cannot prove completeness.
1. Repeat offline discovery. Compare the structured snapshots by identity, then action and ordered middleware. Review additions, removals, server changes, remaps and access changes. A parser or discovery failure cannot establish that routes were removed.
2. Use `piu diff-sync PROJECT_ID "$TARGET"` as a file inventory. Check that HEAD still equals the pinned commit. Hash every relevant input, including routes, service providers, configuration, Composer metadata, bootstrap, annotations, middleware, traits, helpers, base classes, validators, DTOs, serializers and models. Propagate changes to dependent endpoints even when their controller files are unchanged. Widen to a full scan when impact is unclear.
3. Recompute method boundaries in the new source before hashing. Include attributes, imports and shared dependencies. Re-extract new or affected methods, validation, inputs, responses and effects. Recompute schema hashes over casts, visibility, accessors, relations and serialization. Reanalyze all consumers of changed contracts.
4. Create missing requests, refresh changed configs and documentation by ID, and merge affected models with their dependencies. Recheck links and auth for each affected route. Flag renames, removals and obsolete models for review without automatic deletion. Reconcile intentional skips and edits before stamping verified entities.
5. Stage a candidate manifest with refreshed hashes, snapshot, mappings and pending work. Keep the last verified checkpoint until the restart checks pass.

## Checkpoint and recovery

Steps 7.2–7.3 use a private directory outside both the checkout and temporary export. Hash pinned files with `shasum -a 256 "$REPO/app/Controller/TaskController.php"`. Compute method and schema digests locally without emitting source. Store only sanitized metadata. An illustrative manifest fragment follows.

```json
{
  "version": 1,
  "project_id": "PROJECT_ID",
  "repository": "service-name",
  "framework": "hyperf",
  "commit": "FULL_COMMIT_ID",
  "synced_at": "2026-03-26T10:00:00Z",
  "route_count": 1,
  "routes": [{"server":"http","method":"GET","path":"/user/tasks","action":"TaskController::index","middleware":[]}],
  "collection_map": {"/user":"COLLECTION_ID"},
  "request_map": {"http GET /user/tasks":"REQUEST_ID"},
  "model_map": {"task.list.response":"MODEL_ID"},
  "file_hashes": {
    "app/Controller/TaskController.php": {
      "file_hash":"sha256:…",
      "methods":{"index":{"line_start":20,"line_end":38,"method_hash":"sha256:…","request_ids":["REQUEST_ID"],"response_model_id":"MODEL_ID"}}
    },
    "app/Model/Task.php":{"file_hash":"sha256:…","schema_hash":"sha256:…","model_id":"MODEL_ID"}
  }
}
```

Keep a separate pending journal of batch IDs, expected counts, versions, description hashes, revisions, model links, conflicts and failures. Include dependency mappings and extraction tool versions. Never record secrets, transport errors verbatim or full configs.

- On transaction failure or a lost reply, stop writing. Use the [restart procedure](../SKILL.md#phase-6-verify-and-record-progress) to restart Piu and read the durable state in a fresh session. Check the import separately from independently committed batches. A same-session read or a successful scan report alone cannot prove durability.
- Compare by ID and stable key. Reapply only missing or stale changes after reviewing newer edits. Re-read skipped requests, preserve existing links and reconcile counts, warnings and versions. Repeat the restart check after repairs.
- After [Phase 6](../SKILL.md#phase-6-verify-and-record-progress) succeeds, verify the saved project revision, then atomically rename the candidate over the previous manifest on the same filesystem. If interrupted between these writes, compare both revisions and reverify Piu before promoting or rebuilding the candidate. Keep the pending journal until they agree.

## Edge cases

- **Split middleware groups** can share one prefix while requiring distinct per-request auth. Check each group separately.
- **Closures** remain in inventory. Document the closure or explicitly flag an unresolved handler.
- **Shared controller methods** can share analysis and equivalent models. Keep separate requests for each route and method, including GET and POST on the same path.
- **Serialization overrides** such as `toArray()` and conditional relation loading can change the shape. Document variants.
- **File uploads** need field names, limits, MIME rules and multipart documentation. Piu does not transmit multipart files.
- **No validation rules** requires tracing request reads, casts and defaults. Mark the inferred contract as unvalidated.
