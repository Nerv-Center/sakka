use super::*;
use crate::test_support::{cleanup, pool, reject_write};
use crate::users::Role;
use sakka_content::content::table_sources::{CsvDelimiter, JsonColumn, MissingCell};

async fn acting(pool: &crate::Pool, id: i64) -> crate::test_support::TestWriter {
    crate::test_support::writer(pool, id).await
}
const ID: &str = "12345678-1234-4abc-8abc-123456789abc";
const ENDPOINT: &str = "https://example.com/old.csv";
fn mapping() -> TableMappingV1 {
    TableMappingV1::Csv {
        delimiter: CsvDelimiter::Comma,
        header: false,
    }
}
struct Actors {
    admin: i64,
    author: i64,
    reader: i64,
    outsider: i64,
    system_admin: i64,
}
async fn fixture() -> (crate::Pool, Actors) {
    let pool = pool().await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News'),('other','Other')")
        .execute(&pool)
        .await
        .unwrap();
    let admin = crate::users::create(&pool, "owner", "test-hash", Role::User)
        .await
        .unwrap();
    let author = crate::users::create(&pool, "author", "test-hash", Role::User)
        .await
        .unwrap();
    let reader = crate::users::create(&pool, "reader", "test-hash", Role::User)
        .await
        .unwrap();
    let outsider = crate::users::create(&pool, "outside", "test-hash", Role::User)
        .await
        .unwrap();
    let system_admin = crate::users::create(&pool, "system", "test-hash", Role::Admin)
        .await
        .unwrap();
    crate::permissions::set(&pool, admin, "news", "space-admin")
        .await
        .unwrap();
    crate::permissions::set(&pool, author, "news", "author")
        .await
        .unwrap();
    crate::permissions::set(&pool, reader, "news", "reader")
        .await
        .unwrap();
    crate::permissions::set(&pool, outsider, "other", "space-admin")
        .await
        .unwrap();
    (
        pool,
        Actors {
            admin,
            author,
            reader,
            outsider,
            system_admin,
        },
    )
}
async fn seed(pool: &crate::Pool, actor: i64) -> ConnectionConfig {
    create(
        pool,
        acting(pool, actor).await.grant(),
        "news",
        ID,
        "Original",
        ENDPOINT,
        &mapping(),
    )
    .await
    .unwrap()
}
async fn revisions(pool: &crate::Pool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM table_source_connection_revisions")
        .fetch_one(pool)
        .await
        .unwrap()
}
#[tokio::test]
async fn table_sources_create_list_get_and_immutable_revision_freeze() {
    let (pool, a) = fixture().await;
    let first = seed(&pool, a.admin).await;
    assert_eq!(first.revision, 1);
    assert_eq!(first.connection.current_revision, 1);
    assert!(!first.connection.disabled);
    let list = list(&pool, a.author, "news").await.unwrap();
    assert_eq!(list, vec![first.connection.clone()]);
    assert!(!format!("{first:?}").contains("example.com"));
    let next_mapping = TableMappingV1::Csv {
        delimiter: CsvDelimiter::Tab,
        header: true,
    };
    let next = update(
        &pool,
        acting(&pool, a.admin).await.grant(),
        "news",
        ID,
        1,
        "Changed",
        "https://example.com/new.csv",
        &next_mapping,
    )
    .await
    .unwrap();
    assert_eq!(next.revision, 2);
    assert_eq!(next.mapping, next_mapping);
    assert_eq!(get(&pool, a.author, "news", ID).await.unwrap(), next);
    let old = get_revision(&pool, a.author, "news", ID, 1).await.unwrap();
    assert_eq!(old.endpoint, ENDPOINT);
    assert_eq!(old.mapping, mapping());
    assert_eq!(old.created_at, first.created_at);
    assert_eq!(old.connection.current_revision, 2);
    assert_eq!(revisions(&pool).await, 2);
    let attempted=sqlx::query(crate::sq("UPDATE table_source_connection_revisions SET endpoint=$1 WHERE connection_id=$2 AND revision=$3"))
        .bind("https://example.com/rewrite.csv").bind(ID).bind(1i64).execute(&pool).await;
    assert!(attempted.is_err());
    assert_eq!(
        get_revision(&pool, a.admin, "news", ID, 1)
            .await
            .unwrap()
            .endpoint,
        ENDPOINT
    );
    cleanup(pool).await;
}
#[tokio::test]
async fn table_sources_cas_conflict_and_concurrent_writes_have_no_partial_revision() {
    let (pool, a) = fixture().await;
    seed(&pool, a.admin).await;
    let one = mapping();
    let two = mapping();
    let admin = acting(&pool, a.admin).await;
    let (left, right) = tokio::join!(
        update(&pool, admin.grant(), "news", ID, 1, "Left", ENDPOINT, &one),
        update(&pool, admin.grant(), "news", ID, 1, "Right", ENDPOINT, &two)
    );
    assert_ne!(left.is_ok(), right.is_ok());
    assert!(
        matches!(left, Err(ConnectionError::Conflict))
            || matches!(right, Err(ConnectionError::Conflict))
    );
    assert_eq!(revisions(&pool).await, 2);
    assert!(matches!(
        update(
            &pool,
            acting(&pool, a.admin).await.grant(),
            "news",
            ID,
            1,
            "Stale",
            ENDPOINT,
            &mapping()
        )
        .await,
        Err(ConnectionError::Conflict)
    ));
    assert!(matches!(
        create(
            &pool,
            acting(&pool, a.admin).await.grant(),
            "news",
            ID,
            "Duplicate",
            ENDPOINT,
            &mapping()
        )
        .await,
        Err(ConnectionError::Conflict)
    ));
    assert_eq!(revisions(&pool).await, 2);
    cleanup(pool).await;
}
#[tokio::test]
async fn table_sources_current_roles_scope_every_read_and_write() {
    let (pool, a) = fixture().await;
    seed(&pool, a.admin).await;
    for actor in [a.reader, a.outsider, a.system_admin] {
        assert!(matches!(
            get(&pool, actor, "news", ID).await,
            Err(ConnectionError::Denied)
        ));
        assert!(matches!(
            list(&pool, actor, "news").await,
            Err(ConnectionError::Denied)
        ));
        assert!(matches!(
            get_revision(&pool, actor, "news", ID, 1).await,
            Err(ConnectionError::Denied)
        ));
    }
    for actor in [a.author, a.reader, a.outsider, a.system_admin] {
        assert!(matches!(
            create(
                &pool,
                acting(&pool, actor).await.grant(),
                "news",
                "00000000-0000-0000-0000-000000000000",
                "Denied",
                ENDPOINT,
                &mapping()
            )
            .await,
            Err(ConnectionError::Denied)
        ));
        assert!(matches!(
            update(
                &pool,
                acting(&pool, actor).await.grant(),
                "news",
                ID,
                1,
                "Denied",
                ENDPOINT,
                &mapping()
            )
            .await,
            Err(ConnectionError::Denied)
        ));
        assert!(matches!(
            disable(&pool, acting(&pool, actor).await.grant(), "news", ID, 1).await,
            Err(ConnectionError::Denied)
        ));
    }
    assert!(matches!(
        get(&pool, a.outsider, "other", ID).await,
        Err(ConnectionError::Missing)
    ));
    assert!(matches!(
        update(
            &pool,
            acting(&pool, a.outsider).await.grant(),
            "other",
            ID,
            1,
            "Wrong space",
            ENDPOINT,
            &mapping()
        )
        .await,
        Err(ConnectionError::Missing)
    ));
    assert!(list(&pool, a.outsider, "other").await.unwrap().is_empty());
    crate::permissions::set(&pool, a.reader, "news", "editor")
        .await
        .unwrap();
    assert!(get(&pool, a.reader, "news", ID).await.is_ok());
    cleanup(pool).await;
}
#[tokio::test]
async fn table_sources_revoked_or_deleted_actor_is_denied_using_fresh_membership() {
    let (pool, a) = fixture().await;
    seed(&pool, a.admin).await;
    assert!(get(&pool, a.admin, "news", ID).await.is_ok());
    crate::permissions::set(&pool, a.admin, "news", "reader")
        .await
        .unwrap();
    assert!(matches!(
        update(
            &pool,
            acting(&pool, a.admin).await.grant(),
            "news",
            ID,
            1,
            "Stale authority",
            ENDPOINT,
            &mapping()
        )
        .await,
        Err(ConnectionError::Denied)
    ));
    crate::permissions::delete(&pool, a.admin, "news")
        .await
        .unwrap();
    assert!(matches!(
        get(&pool, a.admin, "news", ID).await,
        Err(ConnectionError::Denied)
    ));
    crate::permissions::set(&pool, a.author, "news", "space-admin")
        .await
        .unwrap();
    assert!(
        update(
            &pool,
            acting(&pool, a.author).await.grant(),
            "news",
            ID,
            1,
            "Another administrator",
            ENDPOINT,
            &mapping()
        )
        .await
        .is_ok()
    );
    sqlx::query(crate::sq("DELETE FROM users WHERE id=$1"))
        .bind(a.admin)
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        list(&pool, a.admin, "news").await,
        Err(ConnectionError::Denied)
    ));
    let creator: Option<i64> = sqlx::query_scalar(crate::sq(
        "SELECT created_by FROM table_source_connections WHERE id=$1",
    ))
    .bind(ID)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(creator, None);
    assert!(get(&pool, a.author, "news", ID).await.is_ok());
    cleanup(pool).await;
}
#[tokio::test]
async fn table_sources_disabled_state_retains_frozen_configs_and_never_auto_enables() {
    let (pool, a) = fixture().await;
    seed(&pool, a.admin).await;
    let disabled = disable(&pool, acting(&pool, a.admin).await.grant(), "news", ID, 1)
        .await
        .unwrap();
    assert_eq!(disabled.revision, 2);
    assert!(disabled.connection.disabled);
    assert!(matches!(
        disable(&pool, acting(&pool, a.admin).await.grant(), "news", ID, 1).await,
        Err(ConnectionError::Conflict)
    ));
    assert_eq!(
        disable(&pool, acting(&pool, a.admin).await.grant(), "news", ID, 2)
            .await
            .unwrap(),
        disabled
    );
    let next = update(
        &pool,
        acting(&pool, a.admin).await.grant(),
        "news",
        ID,
        2,
        "Still disabled",
        ENDPOINT,
        &mapping(),
    )
    .await
    .unwrap();
    assert!(next.connection.disabled);
    assert_eq!(next.revision, 3);
    assert_eq!(
        get_revision(&pool, a.author, "news", ID, 1)
            .await
            .unwrap()
            .endpoint,
        ENDPOINT
    );
    assert!(list(&pool, a.author, "news").await.unwrap()[0].disabled);
    cleanup(pool).await;
}
#[tokio::test]
async fn table_sources_revision_insert_failure_rolls_back_initial_connection() {
    let (pool, a) = fixture().await;
    reject_write(&pool, "table_source_connection_revisions", "INSERT").await;
    assert!(matches!(
        create(
            &pool,
            acting(&pool, a.admin).await.grant(),
            "news",
            ID,
            "Failed",
            ENDPOINT,
            &mapping()
        )
        .await,
        Err(ConnectionError::Storage(_))
    ));
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM table_source_connections")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    assert_eq!(revisions(&pool).await, 0);
    cleanup(pool).await;
}
#[tokio::test]
async fn table_sources_pointer_write_failure_rolls_back_appended_revision() {
    let (pool, a) = fixture().await;
    let first = seed(&pool, a.admin).await;
    reject_write(&pool, "table_source_connections", "UPDATE").await;
    assert!(matches!(
        update(
            &pool,
            acting(&pool, a.admin).await.grant(),
            "news",
            ID,
            1,
            "Failed",
            "https://example.com/fail.csv",
            &mapping()
        )
        .await,
        Err(ConnectionError::Storage(_))
    ));
    assert_eq!(get(&pool, a.admin, "news", ID).await.unwrap(), first);
    assert_eq!(revisions(&pool).await, 1);
    cleanup(pool).await;
}
#[tokio::test]
async fn table_sources_invalid_inputs_and_counter_overflow_fail_without_writes() {
    let (pool, a) = fixture().await;
    for id in [
        "../escape",
        "1234567812344abc8abc123456789abc",
        "12345678-1234-4ABC-8ABC-123456789ABC",
    ] {
        assert!(matches!(
            create(
                &pool,
                acting(&pool, a.admin).await.grant(),
                "news",
                id,
                "Label",
                ENDPOINT,
                &mapping()
            )
            .await,
            Err(ConnectionError::Invalid(_))
        ));
    }
    assert!(matches!(
        create(
            &pool,
            acting(&pool, a.admin).await.grant(),
            "news",
            ID,
            &"x".repeat(257),
            ENDPOINT,
            &mapping()
        )
        .await,
        Err(ConnectionError::Limit)
    ));
    assert!(matches!(
        create(
            &pool,
            acting(&pool, a.admin).await.grant(),
            "news",
            ID,
            "Label",
            &"x".repeat(4097),
            &mapping()
        )
        .await,
        Err(ConnectionError::Limit)
    ));
    let invalid = TableMappingV1::Json {
        array_pointer: "not-pointer".into(),
        columns: vec![JsonColumn {
            pointer: "/x".into(),
            title: "X".into(),
        }],
        missing: MissingCell::Error,
        header: true,
    };
    assert!(matches!(
        create(
            &pool,
            acting(&pool, a.admin).await.grant(),
            "news",
            ID,
            "Label",
            ENDPOINT,
            &invalid
        )
        .await,
        Err(ConnectionError::Invalid(_))
    ));
    assert_eq!(revisions(&pool).await, 0);
    seed(&pool, a.admin).await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query(crate::sq("INSERT INTO table_source_connection_revisions(connection_id,revision,endpoint,mapping_json,created_at) SELECT connection_id,$1,endpoint,mapping_json,created_at FROM table_source_connection_revisions WHERE connection_id=$2 AND revision=$3"))
        .bind(i64::MAX).bind(ID).bind(1i64).execute(&mut *tx).await.unwrap();
    sqlx::query(crate::sq(
        "UPDATE table_source_connections SET current_revision=$1 WHERE id=$2",
    ))
    .bind(i64::MAX)
    .bind(ID)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(matches!(
        update(
            &pool,
            acting(&pool, a.admin).await.grant(),
            "news",
            ID,
            i64::MAX,
            "Overflow",
            ENDPOINT,
            &mapping()
        )
        .await,
        Err(ConnectionError::Limit)
    ));
    assert_eq!(revisions(&pool).await, 2);
    cleanup(pool).await;
}
#[tokio::test]
async fn table_sources_current_pointer_is_a_deferred_foreign_key() {
    let (pool, a) = fixture().await;
    seed(&pool, a.admin).await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query(crate::sq(
        "UPDATE table_source_connections SET current_revision=$1 WHERE id=$2",
    ))
    .bind(999i64)
    .bind(ID)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert!(tx.commit().await.is_err());
    assert_eq!(get(&pool, a.admin, "news", ID).await.unwrap().revision, 1);
    cleanup(pool).await;
}

#[tokio::test]
async fn table_sources_space_rename_and_deletion_keep_identity_and_cascade_history() {
    let (pool, a) = fixture().await;
    seed(&pool, a.admin).await;
    crate::spaces::rename(&pool, "news", "renamed")
        .await
        .unwrap();
    let renamed = get(&pool, a.admin, "renamed", ID).await.unwrap();
    assert_eq!(renamed.connection.id, ID);
    assert_eq!(renamed.connection.space_slug, "renamed");
    assert_eq!(
        get_revision(&pool, a.admin, "renamed", ID, 1)
            .await
            .unwrap()
            .endpoint,
        ENDPOINT
    );
    assert!(matches!(
        get(&pool, a.admin, "news", ID).await,
        Err(ConnectionError::Missing)
    ));
    crate::spaces::delete(&pool, "renamed").await.unwrap();
    assert_eq!(revisions(&pool).await, 0);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM table_source_connections")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    cleanup(pool).await;
}
#[tokio::test]
async fn table_sources_exact_text_limits_and_ghost_membership_are_explicit() {
    let (pool, a) = fixture().await;
    crate::permissions::set(&pool, a.admin, "ghost", "space-admin")
        .await
        .unwrap();
    assert!(matches!(
        create(
            &pool,
            acting(&pool, a.admin).await.grant(),
            "ghost",
            ID,
            "Label",
            ENDPOINT,
            &mapping()
        )
        .await,
        Err(ConnectionError::Missing)
    ));
    let prefix = "https://example.com/";
    let endpoint = format!("{prefix}{}", "x".repeat(4096 - prefix.len()));
    let created = create(
        &pool,
        acting(&pool, a.admin).await.grant(),
        "news",
        ID,
        &"x".repeat(256),
        &endpoint,
        &mapping(),
    )
    .await
    .unwrap();
    assert_eq!(created.endpoint.len(), 4096);
    assert_eq!(created.connection.label.len(), 256);
    let oversized_mapping = TableMappingV1::Json {
        array_pointer: "/data".into(),
        columns: vec![
            JsonColumn {
                pointer: "/x".into(),
                title: "x".repeat(16384)
            };
            64
        ],
        missing: MissingCell::Error,
        header: false,
    };
    assert!(matches!(
        update(
            &pool,
            acting(&pool, a.admin).await.grant(),
            "news",
            ID,
            1,
            "Large",
            ENDPOINT,
            &oversized_mapping
        )
        .await,
        Err(ConnectionError::Limit)
    ));
    assert_eq!(revisions(&pool).await, 1);
    cleanup(pool).await;
}

#[cfg(feature = "postgres")]
#[tokio::test]
async fn table_sources_waiting_cas_reads_the_committed_revision_before_classifying_conflict() {
    use std::time::Duration;
    let (pool, a) = fixture().await;
    seed(&pool, a.admin).await;
    let mut holder = pool.begin().await.unwrap();
    let holder_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *holder)
        .await
        .unwrap();
    sqlx::query("INSERT INTO table_source_connection_revisions(connection_id,revision,endpoint,mapping_json,created_at) SELECT connection_id,2,endpoint,mapping_json,created_at FROM table_source_connection_revisions WHERE connection_id=$1 AND revision=1")
        .bind(ID).execute(&mut *holder).await.unwrap();
    sqlx::query("UPDATE table_source_connections SET current_revision=2,label='Committed holder' WHERE id=$1")
        .bind(ID).execute(&mut *holder).await.unwrap();
    let waiter_pool = pool.clone();
    let actor = acting(&pool, a.admin).await;
    let waiter = tokio::spawn(async move {
        update(
            &waiter_pool,
            actor.grant(),
            "news",
            ID,
            1,
            "Stale waiter",
            ENDPOINT,
            &mapping(),
        )
        .await
    });
    // Observe the actual row-lock wait before committing. No scheduler timing
    // guess or access to an upstream endpoint is part of this regression.
    let blocked=tokio::time::timeout(crate::test_support::HANG_LIMIT,async {
        loop {
            let waiting:bool=sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE application_name=current_setting('application_name') AND $1=ANY(pg_blocking_pids(pid)))")
                .bind(holder_pid).fetch_one(&pool).await.unwrap();
            if waiting { break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }).await;
    // Release the holder even if wait detection failed, so a failed assertion
    // cannot leave a transaction blocking the spawned operation or schema cleanup.
    holder.commit().await.unwrap();
    let result = tokio::time::timeout(crate::test_support::HANG_LIMIT, waiter)
        .await
        .unwrap()
        .unwrap();
    let revision_count = revisions(&pool).await;
    let current = get(&pool, a.author, "news", ID).await.unwrap();
    cleanup(pool).await;
    assert!(
        blocked.is_ok(),
        "The competing update never reached the holder's row lock"
    );
    assert!(
        matches!(result, Err(ConnectionError::Conflict)),
        "Expected a stale revision conflict, got {result:?}"
    );
    assert_eq!(revision_count, 2);
    assert_eq!(current.revision, 2);
    assert_eq!(current.connection.label, "Committed holder");
}

#[tokio::test]
async fn non_blog_space_allows_connections() {
    let (pool, actors) = fixture().await;
    sqlx::query("UPDATE spaces SET space_type='wiki' WHERE slug='news'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        seed(&pool, actors.admin).await.connection.space_slug,
        "news"
    );
    assert_eq!(list(&pool, actors.author, "news").await.unwrap().len(), 1);
    cleanup(pool).await;
}
