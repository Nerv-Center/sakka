use super::*;
use crate::test_support::{
    capture_database, cleanup, copy_captured_database, pool, postgres_pool, reconnect,
    shared_database_firewall_pool, shared_database_pool,
};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// Columns that record when and how long each migration ran.
const MIGRATION_RUN_COLUMNS: [(&str, &str); 2] = [
    ("_sqlx_migrations", "installed_on"),
    ("_sqlx_migrations", "execution_time"),
];

/// Columns the startup data upgrade stamps with the current time, which a
/// copy keeps from when the template was made. The publication queue clock
/// only moves to the larger of itself plus one and the current time
/// (`sidebars::lock_queue`), so an older value gives the same next value.
/// The Rating list's row is stamped too, so both timestamps are ignored.
const UPGRADE_TIME_COLUMNS: [(&str, &str); 3] = [
    ("publication_queue_state", "last_created_at"),
    ("tag_lists", "created_at"),
    ("tag_lists", "updated_at"),
];

/// Settings rows migration 0062 inserts with `updated_at` set to the current
/// time, which a copy keeps from when the template was made. `updated_at` is
/// only ever compared with 0, the placeholder of the rows the migrations
/// seed for `settings::seed_site_settings`, so an older value behaves the
/// same.
const STAMPED_SETTINGS: [&str; 2] = ["home.sections", "site.nav_links"];

/// How far ahead of now the sweep tests date a fixture that has to stay
/// recent, and the grace test sets its clock: further than any test runs, so
/// no sweep finds such a fixture old.
const RECENT_AHEAD_SECONDS: i64 = 3600;

async fn exists(connection: &mut PgConnection, schema: &str) -> bool {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = $1)")
        .bind(schema)
        .fetch_one(&mut *connection)
        .await
        .unwrap()
}

async fn database_exists(connection: &mut PgConnection, database: &str) -> bool {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = $1)")
        .bind(database)
        .fetch_one(&mut *connection)
        .await
        .unwrap()
}

/// Wait until `sessions` sessions are named after any of `names`. A closed
/// connection's server process ends a moment after the client lets go.
async fn wait_for_named_sessions(connection: &mut PgConnection, names: Vec<String>, sessions: i64) {
    tokio::time::timeout(crate::test_support::HANG_LIMIT, async {
        loop {
            let named: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM pg_stat_activity WHERE application_name = ANY($1)",
            )
            .bind(&names)
            .fetch_one(&mut *connection)
            .await
            .unwrap();
            if named == sessions {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("sessions named after the released fixtures ended");
}

/// Create `schema` dated `created` in one transaction, so no sweep finds it
/// undated.
async fn create_dated_schema(connection: &mut PgConnection, schema: &str, created: i64) {
    let mut dated = connection.begin().await.unwrap();
    execute(&mut dated, format!("CREATE SCHEMA {schema}")).await;
    execute(
        &mut dated,
        format!("COMMENT ON SCHEMA {schema} IS '{created}'"),
    )
    .await;
    dated.commit().await.unwrap();
}

/// A new fixture drops schemas finished tests left behind: an old one no
/// session names, and one with no creation time. A recent unnamed schema,
/// which a test reopening its pool may own, and an old schema a live
/// session names stay.
#[tokio::test]
async fn fixtures_drop_schemas_left_behind_and_keep_live_or_recent_ones() {
    let (stale, undated, recent, held) = (
        fixture_name(),
        fixture_name(),
        fixture_name(),
        fixture_name(),
    );
    let mut setup = admin("fixture-schema-test").await;
    let current = now(&mut setup).await;
    // Fixtures in other tests sweep schemas at any moment. Each schema
    // appears already dated, and `held` already has its session, so any
    // sweep finds each one as this test describes it.
    let holder = admin(&held).await;
    let old = current - 2 * ORPHAN_GRACE_SECONDS;
    execute(&mut setup, format!("CREATE SCHEMA {undated}")).await;
    for (schema, created) in [
        (&stale, old),
        (&recent, current + RECENT_AHEAD_SECONDS),
        (&held, old),
    ] {
        create_dated_schema(&mut setup, schema, created).await;
    }

    let pool = postgres_pool(sqlx::migrate!("./firewall-migrations-pg")).await;

    assert!(
        !exists(&mut setup, &stale).await,
        "an old unnamed schema is dropped"
    );
    assert!(
        !exists(&mut setup, &undated).await,
        "an undated schema is dropped"
    );
    assert!(exists(&mut setup, &recent).await, "a recent schema is kept");
    assert!(
        exists(&mut setup, &held).await,
        "a schema with a live session is kept"
    );

    for schema in [&recent, &held] {
        execute(&mut setup, format!("DROP SCHEMA {schema} CASCADE")).await;
    }
    holder.close().await.unwrap();
    setup.close().await.unwrap();
    cleanup(pool).await;
}

/// A new fixture drops databases finished tests left behind, by the rules
/// it drops schemas by.
#[tokio::test]
async fn fixtures_drop_databases_left_behind_and_keep_live_or_recent_ones() {
    let (stale, undated, recent, held) = (
        fixture_name(),
        fixture_name(),
        fixture_name(),
        fixture_name(),
    );
    let mut setup = admin("fixture-database-test").await;
    let current = now(&mut setup).await;
    let old = current - 2 * ORPHAN_GRACE_SECONDS;
    // A database cannot be created and dated in one transaction. A session
    // named after each one exists from before the database does until it is
    // dated, so any sweep finds each one as this test describes it.
    let mut holders = Vec::new();
    for (database, created) in [
        (&stale, Some(old)),
        (&undated, None),
        (&recent, Some(current + RECENT_AHEAD_SECONDS)),
        (&held, Some(old)),
    ] {
        let mut holder = admin(database).await;
        execute(&mut holder, format!("CREATE DATABASE {database}")).await;
        if let Some(created) = created {
            execute(
                &mut holder,
                format!("COMMENT ON DATABASE {database} IS '{created}'"),
            )
            .await;
        }
        holders.push(holder);
    }
    let holder = holders.pop().unwrap();
    for released in holders {
        released.close().await.unwrap();
    }
    wait_for_named_sessions(
        &mut setup,
        vec![stale.clone(), undated.clone(), recent.clone()],
        0,
    )
    .await;

    let pool = firewall_database().await;

    assert!(
        !database_exists(&mut setup, &stale).await,
        "an old unnamed database is dropped"
    );
    assert!(
        !database_exists(&mut setup, &undated).await,
        "an undated database is dropped"
    );
    assert!(
        database_exists(&mut setup, &recent).await,
        "a recent database is kept"
    );
    assert!(
        database_exists(&mut setup, &held).await,
        "a database with a live session is kept"
    );

    for database in [&recent, &held] {
        execute(&mut setup, format!("DROP DATABASE {database}")).await;
    }
    holder.close().await.unwrap();
    setup.close().await.unwrap();
    cleanup(pool).await;
}

/// At a given time, an unnamed fixture a second old or a second inside the
/// grace is kept, and one a second past the grace is an orphan, for schemas
/// and databases alike. They are dated an hour ahead of the database clock,
/// so sweeps in other tests find them all recent and leave them alone.
#[tokio::test]
async fn orphans_are_the_fixtures_older_than_the_grace_at_the_given_time() {
    let mut setup = admin("fixture-grace-test").await;
    let at = now(&mut setup).await + RECENT_AHEAD_SECONDS;
    let dates = [
        ("a second old", at - 1, false),
        (
            "a second inside the grace",
            at - ORPHAN_GRACE_SECONDS + 1,
            false,
        ),
        (
            "a second past the grace",
            at - ORPHAN_GRACE_SECONDS - 1,
            true,
        ),
    ];
    let mut schemas = Vec::new();
    let mut databases = Vec::new();
    for (age, created, orphaned) in dates {
        let schema = fixture_name();
        create_dated_schema(&mut setup, &schema, created).await;
        schemas.push((schema, age, orphaned));
        // A database cannot be created and dated in one transaction, so a
        // session named after it exists until it is dated.
        let database = fixture_name();
        let mut holder = admin(&database).await;
        execute(&mut holder, format!("CREATE DATABASE {database}")).await;
        execute(
            &mut holder,
            format!("COMMENT ON DATABASE {database} IS '{created}'"),
        )
        .await;
        holder.close().await.unwrap();
        databases.push((database, age, orphaned));
    }
    let named: Vec<String> = databases.iter().map(|(name, ..)| name.clone()).collect();
    wait_for_named_sessions(&mut setup, named, 0).await;

    let found: Vec<String> = orphans(&mut setup, at)
        .await
        .iter()
        .map(|orphan| orphan.name().to_owned())
        .collect();
    for (kind, fixtures) in [("schema", &schemas), ("database", &databases)] {
        for (name, age, orphaned) in fixtures {
            assert_eq!(
                found.contains(name),
                *orphaned,
                "a {kind} {age} is {}",
                if *orphaned { "an orphan" } else { "kept" }
            );
        }
    }

    for (schema, ..) in &schemas {
        execute(&mut setup, format!("DROP SCHEMA {schema}")).await;
    }
    for (database, ..) in &databases {
        execute(&mut setup, format!("DROP DATABASE {database}")).await;
    }
    setup.close().await.unwrap();
}

/// A sweep drops only names of the fixture form: a schema and a database
/// whose names start like a fixture's but end otherwise stay, undated and
/// unnamed as they are.
#[tokio::test]
async fn a_sweep_keeps_names_that_only_start_like_a_fixture() {
    let name = format!("{FIXTURE_PREFIX}debug");
    let mut setup = admin("fixture-name-test").await;
    execute(&mut setup, format!("DROP SCHEMA IF EXISTS {name}")).await;
    execute(&mut setup, format!("DROP DATABASE IF EXISTS {name}")).await;
    execute(&mut setup, format!("CREATE SCHEMA {name}")).await;
    execute(&mut setup, format!("CREATE DATABASE {name}")).await;

    drop_orphans(&mut setup).await;

    assert!(exists(&mut setup, &name).await, "the schema is kept");
    assert!(
        database_exists(&mut setup, &name).await,
        "the database is kept"
    );
    execute(&mut setup, format!("DROP SCHEMA {name}")).await;
    execute(&mut setup, format!("DROP DATABASE {name}")).await;
    setup.close().await.unwrap();
}

/// A sweep leaves an orphan another sweeper holds the lock on, drops the
/// others, then waits for that lock and drops the held orphan before it
/// returns.
#[tokio::test]
async fn a_sweep_skips_an_orphan_another_sweeper_holds_and_waits_for_it() {
    let (free, held) = (fixture_name(), fixture_name());
    let mut setup = admin("fixture-sweep-test").await;
    let recent = now(&mut setup).await + RECENT_AHEAD_SECONDS;
    // Recent, so sweeps from fixtures in other tests leave both alone and
    // only the sweep below drops them.
    for schema in [&free, &held] {
        create_dated_schema(&mut setup, schema, recent).await;
    }
    let mut other = admin("fixture-sweep-test").await;
    sqlx::query("SELECT pg_advisory_lock($1, hashtext($2))")
        .bind(SWEEP_LOCKS)
        .bind(&held)
        .execute(&mut other)
        .await
        .unwrap();
    let mut sweeper = admin("fixture-sweep-test").await;
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut sweeper)
        .await
        .unwrap();
    // The held orphan comes first, so a sweep that waits for each lock in
    // turn never reaches the free one and fails below.
    let orphans = vec![Orphan::Schema(held.clone()), Orphan::Schema(free.clone())];
    let sweep = tokio::spawn(async move {
        drop_each(&mut sweeper, &orphans).await;
        sweeper
    });

    let waiting = tokio::time::timeout(crate::test_support::HANG_LIMIT, async {
        loop {
            let waiting: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pg_locks
                 WHERE locktype = 'advisory' AND pid = $1 AND NOT granted
                   AND classid = $2::oid AND objid = hashtext($3)::oid AND objsubid = 2)",
            )
            .bind(pid)
            .bind(SWEEP_LOCKS)
            .bind(&held)
            .fetch_one(&mut setup)
            .await
            .unwrap();
            if waiting {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(
        waiting.is_ok(),
        "the sweep never waited for the held orphan"
    );
    assert!(
        !exists(&mut setup, &free).await,
        "the free orphan is dropped"
    );
    assert!(exists(&mut setup, &held).await, "the held orphan is left");
    assert!(!sweep.is_finished(), "the sweep waits for the held orphan");

    sqlx::query("SELECT pg_advisory_unlock($1, hashtext($2))")
        .bind(SWEEP_LOCKS)
        .bind(&held)
        .execute(&mut other)
        .await
        .unwrap();
    let sweeper = sweep.await.unwrap();
    assert!(
        !exists(&mut setup, &held).await,
        "the held orphan is dropped once its lock is free"
    );

    sweeper.close().await.unwrap();
    other.close().await.unwrap();
    setup.close().await.unwrap();
}

/// Wait until the database clock is a second past now. The migrations store
/// the current time in whole seconds, rounded, so each such value a
/// migration stores after this differs from every one stored before.
async fn one_second_later(pool: &crate::Pool) {
    sqlx::query("SELECT pg_sleep_until(clock_timestamp() + interval '1 second')")
        .execute(pool)
        .await
        .unwrap();
}

fn quoted(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}

/// The value `column` of `table` is compared by: NULL for the `updated_at`
/// of [`STAMPED_SETTINGS`], the column itself otherwise.
fn compared_value(table: &str, column: &str) -> String {
    if (table, column) == ("settings", "updated_at") {
        let keys = STAMPED_SETTINGS.map(|key| format!("'{key}'")).join(", ");
        format!("CASE WHEN \"key\" IN ({keys}) THEN NULL ELSE \"updated_at\" END")
    } else {
        quoted(column)
    }
}

/// Definitions in the fixture's schema, one query each, every row one line:
/// each column's type, nullability, default, identity and generation, and
/// each constraint, index and trigger.
const DEFINITIONS: [(&str, &str); 4] = [
    (
        "column",
        "SELECT format('%s.%s %s not null %s default %s identity %s generated %s',
                c.relname, a.attname, format_type(a.atttypid, a.atttypmod),
                a.attnotnull, pg_get_expr(d.adbin, d.adrelid), a.attidentity,
                a.attgenerated)
         FROM pg_attribute a
         JOIN pg_class c ON c.oid = a.attrelid
         JOIN pg_namespace n ON n.oid = c.relnamespace
         LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum
         WHERE n.nspname = current_schema() AND c.relkind IN ('r', 'p')
           AND a.attnum > 0 AND NOT a.attisdropped",
    ),
    (
        "constraint",
        "SELECT format('%s %s %s', c.relname, con.conname, pg_get_constraintdef(con.oid))
         FROM pg_constraint con
         JOIN pg_namespace n ON n.oid = con.connamespace
         LEFT JOIN pg_class c ON c.oid = con.conrelid
         WHERE n.nspname = current_schema()",
    ),
    (
        "index",
        "SELECT indexdef FROM pg_indexes WHERE schemaname = current_schema()",
    ),
    (
        "trigger",
        "SELECT pg_get_triggerdef(t.oid)
         FROM pg_trigger t
         JOIN pg_class c ON c.oid = t.tgrelid
         JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname = current_schema() AND NOT t.tgisinternal",
    ),
];

/// [`DEFINITIONS`] and every sequence's definition and position, with the
/// schema's name left out: a copy's schema is `public`, a schema fixture's
/// is its own.
async fn definitions(pool: &crate::Pool) -> Vec<String> {
    let mut lines = Vec::new();
    for (kind, query) in DEFINITIONS {
        let rows: Vec<String> = sqlx::query_scalar(query).fetch_all(pool).await.unwrap();
        lines.extend(rows.into_iter().map(|row| format!("{kind} {row}")));
    }
    let sequences: Vec<(String, String)> = sqlx::query_as(
        "SELECT sequencename::text,
                format('%s start %s min %s max %s by %s cycle %s', data_type,
                       start_value, min_value, max_value, increment_by, cycle)
         FROM pg_sequences WHERE schemaname = current_schema()",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    for (sequence, definition) in sequences {
        let position: String = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT format('last %s called %s', last_value, is_called) FROM {}",
            quoted(&sequence)
        )))
        .fetch_one(pool)
        .await
        .unwrap();
        lines.push(format!("sequence {sequence} {definition} {position}"));
    }
    let schema: String = sqlx::query_scalar("SELECT current_schema()::text")
        .fetch_one(pool)
        .await
        .unwrap();
    let (quoted_prefix, prefix) = (format!("{}.", quoted(&schema)), format!("{schema}."));
    lines
        .into_iter()
        .map(|line| line.replace(&quoted_prefix, "").replace(&prefix, ""))
        .collect()
}

/// Every table in the fixture's schema with the columns compared, every row
/// of those columns as text, and the [`definitions`], sorted. Leaves out the
/// values of [`MIGRATION_RUN_COLUMNS`] and [`UPGRADE_TIME_COLUMNS`], and the
/// `updated_at` of [`STAMPED_SETTINGS`].
async fn contents(pool: &crate::Pool) -> Vec<String> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT tablename::text FROM pg_tables WHERE schemaname = current_schema()",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let mut contents = Vec::new();
    for table in tables {
        let columns: Vec<String> = sqlx::query_scalar(
            "SELECT column_name::text FROM information_schema.columns
             WHERE table_schema = current_schema() AND table_name = $1
             ORDER BY ordinal_position",
        )
        .bind(&table)
        .fetch_all(pool)
        .await
        .unwrap();
        let compared: Vec<&String> = columns
            .iter()
            .filter(|column| {
                let column = (table.as_str(), column.as_str());
                !MIGRATION_RUN_COLUMNS.contains(&column) && !UPGRADE_TIME_COLUMNS.contains(&column)
            })
            .collect();
        let names: Vec<String> = compared.iter().map(|column| quoted(column)).collect();
        contents.push(format!("{table} ({})", names.join(", ")));
        if compared.is_empty() {
            continue;
        }
        let values: Vec<String> = compared
            .iter()
            .map(|column| compared_value(&table, column))
            .collect();
        let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT ROW({})::text FROM {}",
            values.join(", "),
            quoted(&table)
        )))
        .fetch_all(pool)
        .await
        .unwrap();
        contents.extend(rows.into_iter().map(|row| format!("{table}: {row}")));
    }
    contents.extend(definitions(pool).await);
    contents.sort();
    contents
}

/// A content database fixture holds the definitions and rows a schema
/// fixture migrated and upgraded at least a second later holds, except when
/// and how long each migration ran and the values stamped with the current
/// time.
#[tokio::test]
async fn a_content_copy_matches_a_later_migration() {
    let copy = content_database().await;
    one_second_later(&copy).await;
    let fresh = shared_database_pool().await;
    assert_eq!(contents(&copy).await, contents(&fresh).await);
    cleanup(copy).await;
    cleanup(fresh).await;
}

/// A firewall database fixture holds the definitions and rows a schema
/// fixture migrated at least a second later holds, except when and how long
/// each migration ran.
#[tokio::test]
async fn a_firewall_copy_matches_a_later_migration() {
    let copy = firewall_database().await;
    one_second_later(&copy).await;
    let fresh = shared_database_firewall_pool().await;
    assert_eq!(contents(&copy).await, contents(&fresh).await);
    cleanup(copy).await;
    cleanup(fresh).await;
}

#[tokio::test]
async fn content_copies_are_separate_databases() {
    let (first, second) = (content_database().await, content_database().await);
    sqlx::query("INSERT INTO settings (key, value, updated_at) VALUES ('test.copy', 'first', 0)")
        .execute(&first)
        .await
        .unwrap();
    let seen: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM settings WHERE key = 'test.copy'")
        .fetch_one(&second)
        .await
        .unwrap();
    assert_eq!(seen, 0, "a write to one copy shows in another");
    cleanup(first).await;
    cleanup(second).await;
}

/// Cleanup drops a fixture database while another pool the test opened on
/// it is still connected, as it drops a fixture schema.
#[tokio::test]
async fn cleanup_drops_a_fixture_database_another_pool_is_on() {
    let pool = content_database().await;
    let other = reconnect(&pool).await;
    let database: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(&pool)
        .await
        .unwrap();
    cleanup(pool).await;
    let mut setup = admin("fixture-cleanup-test").await;
    assert!(!database_exists(&mut setup, &database).await);
    other.close().await;
    setup.close().await.unwrap();
}

/// A template build that fails runs once: every later fixture of that kind
/// reports its error instead of building again.
#[tokio::test]
async fn a_failed_template_build_is_reported_without_building_again() {
    static FAILING: Template = OnceCell::const_new();
    static BUILDS: AtomicUsize = AtomicUsize::new(0);
    for _ in 0..2 {
        let attempt = tokio::spawn(template(&FAILING, async {
            BUILDS.fetch_add(1, Ordering::SeqCst);
            panic!("migration 7 failed")
        }));
        let message = panic_message(attempt.await.unwrap_err());
        assert!(message.contains("migration 7 failed"), "{message}");
    }
    assert_eq!(BUILDS.load(Ordering::SeqCst), 1);
}

/// Fixture pools, reopened ones included, never close a connection for being
/// idle or old, which would leave the fixture with no session for a moment.
#[tokio::test]
async fn fixture_pools_keep_their_connections() {
    let database = content_database().await;
    let schema = shared_database_pool().await;
    let reopened = crate::test_support::reopen(&database, std::path::Path::new(".")).await;
    for pool in [&database, &schema, &reopened] {
        assert_eq!(pool.options().get_idle_timeout(), None);
        assert_eq!(pool.options().get_max_lifetime(), None);
    }
    reopened.close().await;
    cleanup(database).await;
    cleanup(schema).await;
}

/// A fixture older than the grace stays while a hold names it, also with
/// every pool on it closed, and a later sweep drops it once the hold is gone.
#[tokio::test]
async fn a_held_fixture_survives_a_sweep_while_its_pools_are_closed() {
    let pool = content_database().await;
    let database = pool
        .connect_options()
        .get_application_name()
        .unwrap()
        .to_owned();
    let mut setup = admin("fixture-hold-test").await;
    let old = now(&mut setup).await - 2 * ORPHAN_GRACE_SECONDS;
    execute(
        &mut setup,
        format!("COMMENT ON DATABASE {database} IS '{old}'"),
    )
    .await;

    let hold = crate::test_support::hold_fixture(&pool).await;
    pool.close().await;
    wait_for_named_sessions(&mut setup, vec![database.clone()], 1).await;
    drop_orphans(&mut setup).await;
    assert!(
        database_exists(&mut setup, &database).await,
        "a held fixture is kept"
    );
    let reopened = reconnect(&pool).await;
    let reached: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(&reopened)
        .await
        .unwrap();
    assert_eq!(reached, database);

    reopened.close().await;
    drop(hold);
    wait_for_named_sessions(&mut setup, vec![database.clone()], 0).await;
    drop_orphans(&mut setup).await;
    assert!(
        !database_exists(&mut setup, &database).await,
        "an old fixture nothing names is dropped"
    );
    setup.close().await.unwrap();
}

/// A captured database has no session on it, so PostgreSQL can copy it, and
/// a session on the shared test database holds its name, so sweeps keep it.
#[tokio::test]
async fn a_captured_database_has_no_session_and_a_held_name() {
    let fixture = pool().await;
    let name = fixture
        .connect_options()
        .get_database()
        .expect("a database fixture pool names its database")
        .to_owned();
    let captured = capture_database(fixture).await;
    let mut admin = admin("capture-check").await;
    // A closed connection's server process ends shortly after the client
    // leaves; PostgreSQL's own copy waits up to 5 s for that too.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let on_fixture = loop {
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM pg_stat_activity WHERE datname = $1")
                .bind(&name)
                .fetch_one(&mut admin)
                .await
                .unwrap();
        if count == 0 || tokio::time::Instant::now() >= deadline {
            break count;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(on_fixture, 0, "sessions connected to the captured database");
    let holding: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_stat_activity \
         WHERE application_name = $1 AND datname IS DISTINCT FROM $1",
    )
    .bind(&name)
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert!(
        holding >= 1,
        "no session on another database holds the captured database's name"
    );
    let later = now(&mut admin).await + ORPHAN_GRACE_SECONDS + 1;
    assert!(
        !orphans(&mut admin, later)
            .await
            .iter()
            .any(|orphan| orphan.name() == name),
        "a sweep would drop the captured database"
    );
    let copy = copy_captured_database(&captured).await;
    copy.close().await;
    admin.close().await.unwrap();
}
