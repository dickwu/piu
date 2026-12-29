use piu_lib::db::{self, DbResult};
use std::process::Command;

// The app keeps its connection for the process lifetime. Exit the writer before
// opening the database again so the assertion cannot see uncommitted writes.
#[tokio::test]
async fn rapid_request_updates_survive_restart() -> DbResult<()> {
    const PHASE: &str = "PIU_REQUEST_TEST_PHASE";
    let Ok(phase) = std::env::var(PHASE) else {
        let dir = std::env::temp_dir().join(format!("piu-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir)?;
        for phase in ["write", "read"] {
            let status = Command::new(std::env::current_exe()?)
                .args(["--exact", "rapid_request_updates_survive_restart"])
                .current_dir(&dir)
                .env(PHASE, phase)
                .status()?;
            assert!(status.success());
        }
        std::fs::remove_dir_all(dir)?;
        return Ok(());
    };

    let cwd = std::env::current_dir()?;
    assert_eq!(
        cwd.parent(),
        Some(std::env::temp_dir().canonicalize()?.as_path())
    );
    assert!(cwd
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("piu-"));
    db::init_db(&cwd.join("requests.db"))
        .await
        .map_err(|e| format!("init: {e}"))?;
    if phase == "write" {
        db::create_project("p", "Fixture", None, None, None, None).await?;
        db::models::create_model("m", "p", "Model", None, None, None, None, Some("key"), None)
            .await?;
        db::create_request("r", None, "p", "Test", Some("{}"), Some("old"))
            .await
            .map_err(|e| format!("create: {e}"))?;
        let mut writes = tokio::task::JoinSet::new();
        for order in 1..=64 {
            writes.spawn(db::update_request(
                "r",
                db::UpdateRequestParams {
                    sort_order: Some(order),
                    ..Default::default()
                },
            ));
        }
        writes.spawn(db::update_request(
            "r",
            db::UpdateRequestParams {
                config: Some(r#"{"description":"new","responseModelId":"m"}"#),
                source_commit_id: Some(Some("new")),
                ..Default::default()
            },
        ));
        while let Some(result) = writes.join_next().await {
            result?.map_err(|e| format!("update: {e}"))?;
        }
        // A model link or editor may still hold the original config.
        let conflict = db::update_request(
            "r",
            db::UpdateRequestParams {
                config: Some("{}"),
                source_commit_id: Some(Some("old")),
                expected_version: Some(1),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
        assert!(conflict.to_string().contains("version"));
        return Ok(());
    }

    assert_eq!(db::list_models("p").await?.len(), 1);
    let saved = db::get_request("r").await?.unwrap();
    assert_eq!(saved.version, 66);
    assert_eq!(saved.source_commit_id.as_deref(), Some("new"));
    assert_eq!(
        saved.config,
        r#"{"description":"new","responseModelId":"m"}"#
    );
    assert_eq!(
        db::get_changelog(Some("request"), Some("r"), 100, 0)
            .await?
            .len(),
        66
    );
    // A failed changelog insert must not leave half of the mutation committed.
    db::get_connection()
        .await?
        .execute("DROP TABLE changelog", ())
        .await?;
    assert!(db::update_request(
        "r",
        db::UpdateRequestParams {
            name: Some("failed"),
            ..Default::default()
        }
    )
    .await
    .is_err());
    let unchanged = db::get_request("r").await?.unwrap();
    assert_eq!(unchanged.name, "Test");
    assert_eq!(unchanged.version, saved.version);
    Ok(())
}
