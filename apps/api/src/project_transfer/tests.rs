use super::archive::Secrets;
use super::*;
use crate::dtos::deployment::UpdateSourceRequest;
use crate::testing::{auth_user, seed_application, test_state_with_network};

async fn seeded() -> (crate::state::state::SharedState, std::path::PathBuf, String) {
    let data_dir = std::env::temp_dir().join(format!("litepod-transfer-{}", uuid::Uuid::now_v7()));
    let (state, path) = test_state_with_network("", data_dir).await;
    let (project_id, _, application_id) = seed_application(&state, "organization-a").await;
    seed_application(&state, "organization-b").await;
    crate::deployment::source::save(
        &state,
        &application_id,
        UpdateSourceRequest {
            deploy_type: "image".into(),
            build_method: "docker".into(),
            git_provider_id: None,
            git_url: None,
            git_branch: None,
            auto_deploy: None,
            watch_paths: None,
            dockerfile_path: None,
            compose_file_path: None,
            compose_public_service: None,
            container_port: Some(8080),
            railpack_project_path: None,
            railpack_start_command: None,
            image_url: Some("registry.example.com/team/api:1".into()),
            registry_username: Some("robot".into()),
            registry_password: Some("registry-token".into()),
            restart_policy: None,
            build_cpu_cores: None,
            build_memory_mib: None,
            build_swap_mib: None,
        },
    )
    .await
    .unwrap();
    crate::deployment::set_environment_variable(
        &state,
        &application_id,
        "runtime",
        "API_KEY",
        "hunter2-secret",
    )
    .await
    .unwrap();
    (state, path, project_id)
}

fn request(archive: ProjectArchive, passphrase: Option<&str>, dry_run: bool) -> ImportRequest {
    ImportRequest {
        archive,
        passphrase: passphrase.map(str::to_owned),
        name: None,
        server_id: Some("organization-b-server".into()),
        server_group_id: None,
        secrets: Vec::new(),
        dry_run,
    }
}

async fn runtime_env(
    state: &crate::state::state::SharedState,
    project_id: &str,
) -> Vec<(String, String)> {
    let application_id: String = sqlx::query_scalar(
        "SELECT a.id FROM applications a JOIN environments e ON e.id = a.environment_id WHERE e.project_id = ?1",
    )
    .bind(project_id)
    .fetch_one(&state.db)
    .await
    .unwrap();
    crate::deployment::decrypted_environment(state, &application_id, "runtime")
        .await
        .unwrap()
}

#[tokio::test]
async fn encrypted_round_trip_keeps_secrets_out_of_the_file() {
    let (state, path, project_id) = seeded().await;
    let passphrase = "correct horse battery";
    let archive = export(&state, "organization-a", &project_id, Some(passphrase))
        .await
        .unwrap();
    let text = serde_json::to_string(&archive).unwrap();
    assert!(!text.contains("hunter2-secret"));
    assert!(!text.contains("registry-token"));
    assert!(matches!(archive.secrets, Secrets::Encrypted { .. }));

    let wrong = import(
        &state,
        "organization-b",
        &auth_user("editor"),
        request(archive.clone(), Some("wrong passphrase!"), false),
    )
    .await;
    assert!(wrong.is_err());

    let preview = import(
        &state,
        "organization-b",
        &auth_user("editor"),
        request(archive.clone(), Some(passphrase), true),
    )
    .await
    .unwrap();
    assert!(preview.conflicts.is_empty(), "{:?}", preview.conflicts);
    assert!(preview.project_id.is_none());
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM projects WHERE organization_id = 'organization-b'",
    )
    .fetch_one(&state.db)
    .await
    .unwrap();
    assert_eq!(count, 1, "a dry run creates nothing");

    let report = import(
        &state,
        "organization-b",
        &auth_user("editor"),
        request(archive.clone(), Some(passphrase), false),
    )
    .await
    .unwrap();
    let imported = report.project_id.unwrap();
    assert_eq!(
        runtime_env(&state, &imported).await,
        vec![("API_KEY".to_string(), "hunter2-secret".to_string())]
    );
    let registry: Option<String> = sqlx::query_scalar(
        "SELECT a.registry_password_encrypted FROM applications a JOIN environments e ON e.id = a.environment_id WHERE e.project_id = ?1",
    )
    .bind(&imported)
    .fetch_one(&state.db)
    .await
    .unwrap();
    assert!(registry.is_some());

    // Importing the same file again collides on the name instead of duplicating.
    let again = import(
        &state,
        "organization-b",
        &auth_user("editor"),
        request(archive, Some(passphrase), true),
    )
    .await
    .unwrap();
    assert_eq!(again.conflicts.len(), 1);

    crate::testing::cleanup_database(&path);
}

#[tokio::test]
async fn placeholders_leave_values_out_and_are_reported() {
    let (state, path, project_id) = seeded().await;
    let archive = export(&state, "organization-a", &project_id, None)
        .await
        .unwrap();
    assert!(
        !serde_json::to_string(&archive)
            .unwrap()
            .contains("hunter2-secret")
    );

    let report = import(
        &state,
        "organization-b",
        &auth_user("editor"),
        request(archive, None, false),
    )
    .await
    .unwrap();
    assert_eq!(report.pending_secrets.len(), 1);
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.contains("registry credentials"))
    );
    assert_eq!(
        runtime_env(&state, &report.project_id.unwrap()).await,
        vec![("API_KEY".to_string(), String::new())]
    );
    crate::testing::cleanup_database(&path);
}

#[tokio::test]
async fn a_server_from_another_organization_is_a_conflict() {
    let (state, path, project_id) = seeded().await;
    let archive = export(&state, "organization-a", &project_id, None)
        .await
        .unwrap();
    let mut foreign = request(archive, None, false);
    foreign.server_id = Some("organization-a-server".into());
    foreign.name = Some("copy".into());
    assert!(
        import(&state, "organization-b", &auth_user("editor"), foreign)
            .await
            .is_err()
    );
    crate::testing::cleanup_database(&path);
}
