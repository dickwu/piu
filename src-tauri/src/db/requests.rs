use super::{get_connection, DbResult};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiRequest {
    pub id: String,
    pub collection_id: Option<String>,
    pub project_id: Option<String>,
    pub name: String,
    pub sort_order: i64,
    pub config: String, // JSON blob
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub source_commit_id: Option<String>,
}

pub fn get_table_sql() -> &'static str {
    "
    CREATE TABLE IF NOT EXISTS api_requests (
        id TEXT PRIMARY KEY,
        collection_id TEXT REFERENCES collections(id) ON DELETE SET NULL,
        project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        name TEXT NOT NULL,
        sort_order INTEGER NOT NULL DEFAULT 0,
        config TEXT NOT NULL DEFAULT '{}',
        version INTEGER NOT NULL DEFAULT 1,
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,
        source_commit_id TEXT DEFAULT NULL
    );
    CREATE INDEX IF NOT EXISTS idx_requests_collection ON api_requests(collection_id);
    "
}

fn default_config() -> String {
    serde_json::json!({
        "method": "GET",
        "url": "",
        "headers": [],
        "params": [],
        "body": {
            "type": "json",
            "content": ""
        },
        "auth": {
            "type": "none"
        }
    })
    .to_string()
}

pub async fn create_request(
    id: &str,
    collection_id: Option<&str>,
    project_id: &str,
    name: &str,
    config: Option<&str>,
    source_commit_id: Option<&str>,
) -> DbResult<ApiRequest> {
    let conn = get_connection().await?;
    let tx = super::begin_immediate(&conn).await?;
    let now = chrono::Utc::now().timestamp_millis();
    let config_str = config.unwrap_or(&default_config()).to_string();

    tx.execute(
        "INSERT INTO api_requests (id, collection_id, project_id, name, sort_order, config, version, created_at, updated_at, source_commit_id)
         VALUES (?1, ?2, ?3, ?4, 0, ?5, 1, ?6, ?6, ?7)",
        turso::params![id, collection_id, project_id, name, config_str.clone(), now, source_commit_id],
    )
    .await?;

    super::changelog::insert_changelog_on(&tx, "request", id, name, 1, "Created request", None)
        .await?;
    tx.commit().await?;

    Ok(ApiRequest {
        id: id.to_string(),
        collection_id: collection_id.map(|s| s.to_string()),
        project_id: Some(project_id.to_string()),
        name: name.to_string(),
        sort_order: 0,
        config: config_str,
        version: 1,
        created_at: now,
        updated_at: now,
        source_commit_id: source_commit_id.map(|s| s.to_string()),
    })
}

#[derive(Default)]
pub struct UpdateRequestParams<'a> {
    pub name: Option<&'a str>,
    pub config: Option<&'a str>,
    pub collection_id: Option<&'a str>,
    pub sort_order: Option<i64>,
    pub move_to_root: bool,
    pub source_commit_id: Option<Option<&'a str>>,
    pub expected_version: Option<i64>,
}

pub async fn update_request(id: &str, params: UpdateRequestParams<'_>) -> DbResult<ApiRequest> {
    let UpdateRequestParams {
        name,
        config,
        collection_id,
        sort_order,
        move_to_root,
        source_commit_id,
        expected_version,
    } = params;
    // Keep the read, target collection lookup, write and changelog in one scope.
    // Callers replacing a config snapshot also supply the version they edited.
    let conn = get_connection().await?;
    let tx = super::begin_immediate(&conn).await?;
    let ApiRequest {
        collection_id: old_collection_id,
        project_id: old_project_id,
        name: old_name,
        sort_order: old_sort_order,
        config: old_config,
        version: old_version,
        created_at,
        source_commit_id: old_source_commit_id,
        ..
    } = get_request_on(&tx, id)
        .await?
        .ok_or_else(|| format!("Request {} not found", id))?;
    if let Some(expected) = expected_version {
        if expected != old_version {
            return Err(format!("Request {id} version conflict: expected {expected}, found {old_version}. Reload before saving.").into());
        }
    }

    // Determine the new collection_id
    let new_collection_id: Option<String> = if move_to_root {
        None
    } else if let Some(cid) = collection_id {
        Some(cid.to_string())
    } else {
        old_collection_id.clone()
    };

    let new_project_id = match new_collection_id.as_deref() {
        Some(cid) if new_collection_id != old_collection_id => {
            let mut rows = tx
                .query(
                    "SELECT project_id FROM collections WHERE id = ?1",
                    turso::params![cid],
                )
                .await?;
            let row = rows
                .next()
                .await?
                .ok_or_else(|| format!("Collection {cid} not found"))?;
            row.get::<Option<String>>(0)?
                .ok_or_else(|| format!("Collection {cid} has no project"))?
        }
        _ => old_project_id
            .clone()
            .ok_or_else(|| format!("Request {id} has no project"))?,
    };

    let new_name: String = name
        .map(|s| s.to_string())
        .unwrap_or_else(|| old_name.clone());
    let new_config: String = config
        .map(|s| s.to_string())
        .unwrap_or_else(|| old_config.clone());
    let new_sort_order = sort_order.unwrap_or(old_sort_order);
    let new_source_commit_id: Option<String> = source_commit_id
        .unwrap_or(old_source_commit_id.as_deref())
        .map(|s| s.to_string());
    let new_version = old_version + 1;
    let now = chrono::Utc::now().timestamp_millis();

    {
        let affected = tx.execute(
            "UPDATE api_requests SET name = ?1, config = ?2, collection_id = ?3, project_id = ?4, sort_order = ?5, version = ?6, updated_at = ?7, source_commit_id = ?8 WHERE id = ?9 AND version = ?10",
            turso::params![new_name.as_str(), new_config.as_str(), new_collection_id.as_deref(), new_project_id.as_str(), new_sort_order, new_version, now, new_source_commit_id.as_deref(), id, old_version],
        )
        .await?;
        if affected == 0 {
            return Err(format!("Request {} was modified or deleted concurrently", id).into());
        }
    }

    // Build change summary
    let mut changes = Vec::new();
    if name.is_some() && new_name != old_name {
        changes.push(format!("Renamed from '{}' to '{}'", old_name, new_name));
    }
    if config.is_some() && new_config != old_config {
        changes.push("Updated request config".to_string());
    }
    if (move_to_root || collection_id.is_some()) && new_collection_id != old_collection_id {
        changes.push("Moved to different collection".to_string());
    }
    if sort_order.is_some() && new_sort_order != old_sort_order {
        changes.push("Reordered".to_string());
    }
    if source_commit_id.is_some()
        && new_source_commit_id.as_deref() != old_source_commit_id.as_deref()
    {
        changes.push("Source commit ID updated".to_string());
    }
    let summary = if changes.is_empty() {
        "Updated request".to_string()
    } else {
        changes.join("; ")
    };

    let diff = serde_json::json!({
        "name": { "old": old_name, "new": new_name },
        "config": { "old": old_config, "new": new_config },
        "collection_id": { "old": old_collection_id, "new": new_collection_id },
        "project_id": { "old": old_project_id, "new": new_project_id },
        "source_commit_id": { "old": old_source_commit_id, "new": new_source_commit_id },
    });

    super::changelog::insert_changelog_on(
        &tx,
        "request",
        id,
        &new_name,
        new_version,
        &summary,
        Some(&diff.to_string()),
    )
    .await?;
    tx.commit().await?;

    Ok(ApiRequest {
        id: id.to_string(),
        collection_id: new_collection_id,
        project_id: Some(new_project_id),
        name: new_name,
        sort_order: new_sort_order,
        config: new_config,
        version: new_version,
        created_at,
        updated_at: now,
        source_commit_id: new_source_commit_id,
    })
}

pub async fn delete_request(id: &str) -> DbResult<()> {
    let conn = get_connection().await?;

    let tx = super::begin_immediate(&conn).await?;
    let mut rows = tx
        .query(
            "SELECT name, version FROM api_requests WHERE id = ?1",
            turso::params![id],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| format!("Request {} not found", id))?;
    let name: String = row.get(0)?;
    let version: i64 = row.get(1)?;
    drop(rows);

    tx.execute("DELETE FROM api_requests WHERE id = ?1", turso::params![id])
        .await?;

    super::changelog::insert_changelog_on(
        &tx,
        "request",
        id,
        &name,
        version + 1,
        "Deleted request",
        None,
    )
    .await?;
    tx.commit().await?;

    Ok(())
}

pub async fn get_request(id: &str) -> DbResult<Option<ApiRequest>> {
    let conn = get_connection().await?;
    get_request_on(&conn, id).await
}

async fn get_request_on(conn: &turso::Connection, id: &str) -> DbResult<Option<ApiRequest>> {
    let mut rows = conn
        .query(
            "SELECT id, collection_id, project_id, name, sort_order, config, version, created_at, updated_at, source_commit_id FROM api_requests WHERE id = ?1",
            turso::params![id],
        )
        .await?;

    if let Some(row) = rows.next().await? {
        Ok(Some(ApiRequest {
            id: row.get(0)?,
            collection_id: row.get::<Option<String>>(1)?,
            project_id: row.get::<Option<String>>(2)?,
            name: row.get(3)?,
            sort_order: row.get(4)?,
            config: row.get(5)?,
            version: row.get(6)?,
            created_at: row.get(7)?,
            updated_at: row.get(8)?,
            source_commit_id: row.get::<Option<String>>(9)?,
        }))
    } else {
        Ok(None)
    }
}

pub async fn list_requests(collection_id: &str) -> DbResult<Vec<ApiRequest>> {
    let conn = get_connection().await?;
    let mut rows = conn
        .query(
            "SELECT id, collection_id, project_id, name, sort_order, config, version, created_at, updated_at, source_commit_id FROM api_requests WHERE collection_id = ?1 ORDER BY sort_order, name",
            turso::params![collection_id],
        )
        .await?;

    let mut requests = Vec::new();
    while let Some(row) = rows.next().await? {
        requests.push(ApiRequest {
            id: row.get(0)?,
            collection_id: row.get::<Option<String>>(1)?,
            project_id: row.get::<Option<String>>(2)?,
            name: row.get(3)?,
            sort_order: row.get(4)?,
            config: row.get(5)?,
            version: row.get(6)?,
            created_at: row.get(7)?,
            updated_at: row.get(8)?,
            source_commit_id: row.get::<Option<String>>(9)?,
        });
    }

    Ok(requests)
}

pub async fn list_root_requests(project_id: &str) -> DbResult<Vec<ApiRequest>> {
    let conn = get_connection().await?;
    let mut rows = conn
        .query(
            "SELECT id, collection_id, project_id, name, sort_order, config, version, created_at, updated_at, source_commit_id FROM api_requests WHERE collection_id IS NULL AND project_id = ?1 ORDER BY sort_order, name",
            turso::params![project_id],
        )
        .await?;

    let mut requests = Vec::new();
    while let Some(row) = rows.next().await? {
        requests.push(ApiRequest {
            id: row.get(0)?,
            collection_id: row.get::<Option<String>>(1)?,
            project_id: row.get::<Option<String>>(2)?,
            name: row.get(3)?,
            sort_order: row.get(4)?,
            config: row.get(5)?,
            version: row.get(6)?,
            created_at: row.get(7)?,
            updated_at: row.get(8)?,
            source_commit_id: row.get::<Option<String>>(9)?,
        });
    }
    Ok(requests)
}

pub async fn count_requests_in_collection(collection_id: &str) -> DbResult<i64> {
    let conn = get_connection().await?;
    let mut rows = conn
        .query(
            "SELECT COUNT(*) FROM api_requests WHERE collection_id = ?1",
            turso::params![collection_id],
        )
        .await?;
    if let Some(row) = rows.next().await? {
        Ok(row.get(0)?)
    } else {
        Ok(0)
    }
}

pub async fn duplicate_request(id: &str, new_id: &str) -> DbResult<ApiRequest> {
    let original = get_request(id)
        .await?
        .ok_or_else(|| format!("Request {} not found", id))?;

    let new_name = format!("{} (copy)", original.name);
    let project_id = original
        .project_id
        .as_deref()
        .ok_or_else(|| format!("Request {} has no project_id", id))?;
    create_request(
        new_id,
        original.collection_id.as_deref(),
        project_id,
        &new_name,
        Some(&original.config),
        None,
    )
    .await
}
