//! PostgreSQL: a world's main and firewall databases are fixture schemas
//! (`sakka_db::test_support`). A capture copies every table of both into the
//! fixture's base schema, under a prefix of the captured world's own, in one
//! REPEATABLE READ transaction, so every copy comes from one snapshot, and
//! records each sequence's position. A restore connects new pools to the
//! target world's schemas and, in one transaction sent in one round trip,
//! empties every table, refills it from the captured copy and sets every
//! sequence. `session_replication_role = replica` keeps triggers and
//! foreign-key checks from running while it does.

use super::Pools;
use crate::api::write_after_revocation::snapshot::{quote_ident, quote_literal};
use sqlx::Connection;
use sqlx::postgres::PgConnection;

/// Longest table name PostgreSQL keeps whole.
const MAX_IDENTIFIER_BYTES: usize = 63;

/// One fixture's captured tables, all in one base fixture schema.
pub(super) struct Store {
    /// Pool of one connection on the base schema, from the first capture
    /// until [`Store::release`] drops the schema. The connection keeps the
    /// schema named, so the cleanup of abandoned fixture schemas leaves it
    /// alone.
    base: Option<sakka_db::Pool>,
    /// Main and firewall schemas of every captured world, dropped at
    /// release.
    worlds: Vec<String>,
}

impl Store {
    pub(super) fn new() -> Self {
        Self {
            base: None,
            worlds: Vec::new(),
        }
    }

    /// Copy every table of `world`'s schemas into the base schema, under
    /// prefixes holding `index`, and write the transaction that restores
    /// them into `target`'s schemas.
    pub(super) async fn capture(&mut self, index: usize, world: &Pools, target: &Pools) -> Base {
        let base = match &self.base {
            Some(base) => base.clone(),
            None => {
                let base = sakka_db::test_support::empty_pool_with_one_connection().await;
                let mut connection = base.acquire().await.expect("database connection");
                require_replication_role(&mut connection).await;
                drop(connection);
                self.base = Some(base.clone());
                base
            }
        };
        let base_schema = schema_of(&base);
        self.worlds
            .extend([schema_of(&world.main), schema_of(&world.firewall)]);
        // The first captured world's pools stay open after its capture, so a
        // task it spawned may still be writing while the tables are copied.
        let mut snapshot = base
            .begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ")
            .await
            .expect("start the capture transaction");
        let mut script = String::from("BEGIN;\nSET LOCAL session_replication_role = replica;\n");
        let mut refill = String::new();
        let mut sequences = String::new();
        for (world_pool, target_pool, kind) in [
            (&world.main, &target.main, "m"),
            (&world.firewall, &target.firewall, "f"),
        ] {
            let schema = schema_of(world_pool);
            let target_schema = schema_of(target_pool);
            require_plain_tables(&mut snapshot, &schema).await;
            let tables: Vec<String> = sqlx::query_scalar(
                "SELECT tablename::text FROM pg_tables WHERE schemaname = $1 ORDER BY 1",
            )
            .bind(&schema)
            .fetch_all(&mut *snapshot)
            .await
            .expect("list the world's tables");
            for table in tables {
                let copy = format!("{kind}{index}_{table}");
                assert!(
                    copy.len() <= MAX_IDENTIFIER_BYTES,
                    "table {table} is too long a name to copy as {copy}"
                );
                let base_table = qualified(&base_schema, &copy);
                sqlx::query(sqlx::AssertSqlSafe(format!(
                    "CREATE TABLE {base_table} AS SELECT * FROM {}",
                    qualified(&schema, &table)
                )))
                .execute(&mut *snapshot)
                .await
                .expect("copy a world table");
                // A generated column is left out: the target computes it
                // again from the columns the refill writes.
                let columns: Vec<String> = sqlx::query_scalar(
                    "SELECT a.attname::text FROM pg_attribute a
                     JOIN pg_class c ON c.oid = a.attrelid
                     JOIN pg_namespace n ON n.oid = c.relnamespace
                     WHERE n.nspname = $1 AND c.relname = $2
                       AND a.attnum > 0 AND NOT a.attisdropped AND a.attgenerated = ''
                     ORDER BY a.attnum",
                )
                .bind(&schema)
                .bind(&table)
                .fetch_all(&mut *snapshot)
                .await
                .expect("list a world table's columns");
                let columns = columns
                    .iter()
                    .map(|column| quote_ident(column))
                    .collect::<Vec<_>>()
                    .join(", ");
                let target_table = qualified(&target_schema, &table);
                script.push_str(&format!("DELETE FROM {target_table};\n"));
                refill.push_str(&format!(
                    "INSERT INTO {target_table} ({columns}) SELECT {columns} FROM {base_table};\n"
                ));
            }
            let names: Vec<String> = sqlx::query_scalar(
                "SELECT sequencename::text FROM pg_sequences WHERE schemaname = $1 ORDER BY 1",
            )
            .bind(&schema)
            .fetch_all(&mut *snapshot)
            .await
            .expect("list the world's sequences");
            for sequence in names {
                let (value, called): (i64, bool) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
                    "SELECT last_value, is_called FROM {}",
                    qualified(&schema, &sequence)
                )))
                .fetch_one(&mut *snapshot)
                .await
                .expect("read a sequence");
                sequences.push_str(&format!(
                    "SELECT setval({}, {value}, {called});\n",
                    quote_literal(&qualified(&target_schema, &sequence))
                ));
            }
        }
        snapshot.commit().await.expect("commit the capture");
        script.push_str(&refill);
        script.push_str(&sequences);
        script.push_str("COMMIT;\n");
        Base { script }
    }

    /// Drop every captured world's schemas and the base schema, and close
    /// the base pool. The worlds' pools are closed by then.
    pub(super) async fn release(&mut self) {
        let Some(base) = self.base.take() else {
            return;
        };
        let base_schema = schema_of(&base);
        for schema in self.worlds.drain(..).chain([base_schema]) {
            sqlx::raw_sql(sqlx::AssertSqlSafe(drop_statement(&schema)))
                .execute(&base)
                .await
                .unwrap_or_else(|error| panic!("drop schema {schema}: {error}"));
        }
        base.close().await;
    }
}

impl Drop for Store {
    /// A fixture that panicked never reached [`Store::release`]. Drop the
    /// base schema now rather than leaving it to a later test process's
    /// cleanup. Drop cannot wait on the test's runtime, so a thread of its
    /// own does the work.
    fn drop(&mut self) {
        let Some(base) = self.base.take() else {
            return;
        };
        let options = (*base.connect_options()).clone();
        let schema = schema_of(&base);
        let statement = drop_statement(&schema);
        let dropped = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| error.to_string())?;
            runtime.block_on(async {
                let mut connection = PgConnection::connect_with(&options)
                    .await
                    .map_err(|error| error.to_string())?;
                sqlx::raw_sql(sqlx::AssertSqlSafe(statement))
                    .execute(&mut connection)
                    .await
                    .map_err(|error| error.to_string())?;
                connection.close().await.map_err(|error| error.to_string())
            })
        })
        .join();
        match dropped {
            Ok(Ok(())) => {}
            Ok(Err(error)) => eprintln!("could not drop base schema {schema}: {error}"),
            Err(_) => {
                eprintln!("could not drop base schema {schema}: the dropping thread panicked");
            }
        }
    }
}

/// The restore transaction of one captured world.
pub(super) struct Base {
    script: String,
}

impl Base {
    pub(super) async fn load(&self, pools: &Pools) {
        sqlx::raw_sql(sqlx::AssertSqlSafe(self.script.clone()))
            .execute(&pools.main)
            .await
            .expect("restore the world's tables");
    }
}

/// New pools on `target`'s schemas.
pub(super) async fn open(target: &Pools) -> Pools {
    Pools {
        main: sakka_db::test_support::reconnect(&target.main).await,
        firewall: sakka_db::test_support::reconnect(&target.firewall).await,
    }
}

/// The fixture's own pools on `target`'s schemas, which restores load and
/// snapshots read through, one statement at a time: one connection each.
pub(super) async fn fixture_pools(target: &Pools) -> Option<Pools> {
    Some(Pools {
        main: sakka_db::test_support::reconnect_with_one_connection(&target.main).await,
        firewall: sakka_db::test_support::reconnect_with_one_connection(&target.firewall).await,
    })
}

/// Tables in schema `$1` that the restore script cannot bring back as a
/// built world has them, one line each.
const UNRESTORABLE_TABLES: &str = "
    WITH s AS (SELECT oid FROM pg_namespace WHERE nspname = $1)
    SELECT format('%s is partitioned or a partition', c.relname)
    FROM pg_class c
    WHERE c.relnamespace = (SELECT oid FROM s) AND (c.relkind = 'p' OR c.relispartition)
    UNION ALL
    SELECT format('%s inherits from or is inherited by another table', c.relname)
    FROM pg_class c
    WHERE c.relnamespace = (SELECT oid FROM s) AND c.relkind = 'r' AND NOT c.relispartition
      AND EXISTS (SELECT 1 FROM pg_inherits i WHERE i.inhrelid = c.oid OR i.inhparent = c.oid)
    UNION ALL
    SELECT format('%s.%s is an identity column that always generates its value',
                  c.relname, a.attname)
    FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid
    WHERE c.relnamespace = (SELECT oid FROM s) AND c.relkind = 'r'
      AND a.attnum > 0 AND NOT a.attisdropped AND a.attidentity = 'a'
    UNION ALL
    SELECT format('%s.%s has type %s, defined in the world schema',
                  c.relname, a.attname, t.typname)
    FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid JOIN pg_type t ON t.oid = a.atttypid
    WHERE c.relnamespace = (SELECT oid FROM s) AND c.relkind = 'r'
      AND a.attnum > 0 AND NOT a.attisdropped AND t.typnamespace = (SELECT oid FROM s)
    UNION ALL
    SELECT format('%s has trigger %s, which fires in replica mode', c.relname, g.tgname)
    FROM pg_trigger g JOIN pg_class c ON c.oid = g.tgrelid
    WHERE c.relnamespace = (SELECT oid FROM s) AND NOT g.tgisinternal
      AND g.tgenabled IN ('A', 'R')
    UNION ALL
    SELECT format('%s has rule %s, which fires in replica mode', c.relname, r.rulename)
    FROM pg_rewrite r JOIN pg_class c ON c.oid = r.ev_class
    WHERE c.relnamespace = (SELECT oid FROM s) AND c.relkind = 'r'
      AND r.ev_enabled IN ('A', 'R')
    ORDER BY 1";

/// Fail when `schema` holds a table the restore script cannot bring back
/// as a built world has it:
/// - an inherited or partitioned table: DELETE and SELECT * on a parent
///   also reach its children's rows, which are then refilled twice;
/// - an identity column that always generates its value: the refill
///   cannot write it (a generated column is left out of the refill and
///   computed again);
/// - a column whose type is defined in the world schema: a later world's
///   copy holds that world's type, which does not cast to the target's;
/// - a trigger or rule that fires in replica mode, which the refill would
///   run.
async fn require_plain_tables(connection: &mut PgConnection, schema: &str) {
    let problems: Vec<String> = sqlx::query_scalar(UNRESTORABLE_TABLES)
        .bind(schema)
        .fetch_all(&mut *connection)
        .await
        .expect("check the world's tables");
    assert!(
        problems.is_empty(),
        "schema {schema} holds tables a restore cannot bring back as built: {}",
        problems.join("; ")
    );
}

/// Fail at once when the database role may not turn off triggers for a
/// transaction, instead of restoring worlds wrongly.
async fn require_replication_role(connection: &mut PgConnection) {
    let role: String = sqlx::query_scalar("SELECT current_user::text")
        .fetch_one(&mut *connection)
        .await
        .expect("read the database role");
    let allowed = sqlx::raw_sql("BEGIN; SET LOCAL session_replication_role = replica; ROLLBACK;")
        .execute(&mut *connection)
        .await;
    if let Err(error) = allowed {
        panic!(
            "restoring a world sets session_replication_role, which database role {role} \
             may not set; run the PostgreSQL tests as a superuser ({error})"
        );
    }
}

/// Drop `schema` and everything in it. A lock another session holds on
/// one of its tables fails the drop after 10 s instead of making it wait
/// for ever.
fn drop_statement(schema: &str) -> String {
    format!(
        "SET lock_timeout = '10s'; DROP SCHEMA IF EXISTS {} CASCADE",
        quote_ident(schema)
    )
}

/// The fixture schema a pool's connections are named after and search.
fn schema_of(pool: &sakka_db::Pool) -> String {
    pool.connect_options()
        .get_application_name()
        .expect("a fixture pool names its schema")
        .to_owned()
}

fn qualified(schema: &str, name: &str) -> String {
    format!("{}.{}", quote_ident(schema), quote_ident(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn world_pools() -> Pools {
        Pools {
            main: sakka_db::test_support::shared_database_pool().await,
            firewall: sakka_db::test_support::shared_database_firewall_pool().await,
        }
    }

    fn base_schema(store: &Store) -> String {
        schema_of(store.base.as_ref().expect("base schema not released"))
    }

    async fn schema_exists(pool: &sakka_db::Pool, schema: &str) -> bool {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = $1)")
            .bind(schema)
            .fetch_one(pool)
            .await
            .expect("look up the schema")
    }

    #[tokio::test]
    async fn release_drops_the_base_schema() {
        let pools = world_pools().await;
        let mut store = Store::new();
        store.capture(0, &pools, &pools).await;
        let schema = base_schema(&store);
        assert!(schema_exists(&pools.main, &schema).await);
        store.release().await;
        assert!(!schema_exists(&pools.main, &schema).await);
    }

    /// The path a panicking fixture takes: the store is dropped unreleased.
    #[tokio::test]
    async fn dropping_an_unreleased_store_drops_its_schema() {
        let pools = world_pools().await;
        let mut store = Store::new();
        store.capture(0, &pools, &pools).await;
        let schema = base_schema(&store);
        drop(store);
        assert!(!schema_exists(&pools.main, &schema).await);
    }

    /// A transaction that commits while a capture is copying lands in all
    /// of the copies or in none. The writer holds the firewall table the
    /// capture copies after every main table, so it commits a row into each
    /// schema after the main tables are copied and before the firewall table
    /// is.
    #[tokio::test]
    async fn a_capture_copies_every_table_from_one_snapshot() {
        let pools = world_pools().await;
        let main = schema_of(&pools.main);
        let allowlist = qualified(&schema_of(&pools.firewall), "allowlist");
        let mut writer = pools.firewall.begin().await.expect("writer");
        // The main table's triggers name other main tables without a schema.
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "SET LOCAL search_path TO {}, {}",
            quote_ident(&main),
            quote_ident(&schema_of(&pools.firewall))
        )))
        .execute(&mut *writer)
        .await
        .expect("search both schemas");
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "LOCK TABLE {allowlist} IN ACCESS EXCLUSIVE MODE"
        )))
        .execute(&mut *writer)
        .await
        .expect("lock the firewall table");
        let capturing = tokio::spawn({
            let pools = pools.clone();
            async move {
                let mut store = Store::new();
                store.capture(0, &pools, &pools).await;
                store
            }
        });
        let observer = sakka_db::test_support::empty_pool().await;
        tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
            loop {
                let waiting: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM pg_locks
                     WHERE relation = $1::regclass AND NOT granted)",
                )
                .bind(&allowlist)
                .fetch_one(&observer)
                .await
                .expect("read the lock table");
                if waiting {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the capture waits for the firewall table");
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO {} (key, value, updated_at) VALUES ('waw_snapshot', '', 0)",
            qualified(&main, "settings")
        )))
        .execute(&mut *writer)
        .await
        .expect("write a main row");
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO {allowlist} (ip) VALUES ('192.0.2.1')"
        )))
        .execute(&mut *writer)
        .await
        .expect("write a firewall row");
        writer.commit().await.expect("commit both rows");
        let mut store = capturing.await.expect("the capture finished");
        let base = base_schema(&store);
        let count = |table: &str, filter: &str| {
            format!(
                "SELECT count(*) FROM {} WHERE {filter}",
                qualified(&base, table)
            )
        };
        let in_main: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(count(
            "m0_settings",
            "key = 'waw_snapshot'",
        )))
        .fetch_one(&observer)
        .await
        .expect("count the main copy");
        let in_firewall: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(count(
            "f0_allowlist",
            "ip = '192.0.2.1'",
        )))
        .fetch_one(&observer)
        .await
        .expect("count the firewall copy");
        store.release().await;
        assert_eq!(
            in_main, in_firewall,
            "the copies hold {in_main} of the main row and {in_firewall} of the firewall row"
        );
    }

    /// A world holding tables the restore script cannot bring back as
    /// built is refused at capture, each table named. Without the check the
    /// capture succeeded.
    #[tokio::test]
    async fn a_capture_refuses_tables_a_restore_cannot_rebuild() {
        let pools = world_pools().await;
        sqlx::raw_sql(
            "CREATE TABLE waw_parent (v integer);
             CREATE TABLE waw_child () INHERITS (waw_parent);
             CREATE TABLE waw_always (id integer GENERATED ALWAYS AS IDENTITY);
             CREATE TYPE waw_mood AS ENUM ('calm');
             CREATE TABLE waw_typed (mood waw_mood);
             CREATE FUNCTION waw_unchanged() RETURNS trigger LANGUAGE plpgsql
                 AS $$BEGIN RETURN NEW; END$$;
             CREATE TABLE waw_triggered (v integer);
             CREATE TRIGGER waw_fires_always BEFORE INSERT ON waw_triggered
                 FOR EACH ROW EXECUTE FUNCTION waw_unchanged();
             ALTER TABLE waw_triggered ENABLE ALWAYS TRIGGER waw_fires_always;
             CREATE TABLE waw_ruled (v integer);
             CREATE TABLE waw_rule_log (v integer);
             CREATE RULE waw_rule_fires_always AS ON INSERT TO waw_ruled
                 DO ALSO INSERT INTO waw_rule_log VALUES (NEW.v);
             ALTER TABLE waw_ruled ENABLE ALWAYS RULE waw_rule_fires_always;",
        )
        .execute(&pools.main)
        .await
        .expect("add tables a restore cannot rebuild");
        let refused = tokio::spawn({
            let pools = pools.clone();
            async move {
                let mut store = Store::new();
                store.capture(0, &pools, &pools).await;
            }
        })
        .await;
        let panic = refused
            .expect_err("the capture refused the world")
            .into_panic();
        let message = panic
            .downcast_ref::<String>()
            .expect("the capture panicked with a message");
        for name in [
            "waw_parent",
            "waw_child",
            "waw_always.id is an identity column",
            "waw_typed",
            "trigger waw_fires_always",
            "rule waw_rule_fires_always",
        ] {
            assert!(message.contains(name), "{name} is not named: {message}");
        }
    }

    /// A stored generated column comes back computed from the restored
    /// columns. Before the refill named its columns, the capture refused the
    /// table, and an `INSERT ... SELECT *` could not write the column.
    #[tokio::test]
    async fn a_restore_brings_back_a_generated_column() {
        let pools = world_pools().await;
        sqlx::raw_sql(
            "CREATE TABLE waw_computed (v integer, w integer GENERATED ALWAYS AS (v + 1) STORED);
             INSERT INTO waw_computed (v) VALUES (41);",
        )
        .execute(&pools.main)
        .await
        .expect("add a table with a generated column");
        let mut store = Store::new();
        let base = store.capture(0, &pools, &pools).await;
        sqlx::raw_sql("UPDATE waw_computed SET v = 1")
            .execute(&pools.main)
            .await
            .expect("change the row");
        base.load(&pools).await;
        let row: (i32, i32) = sqlx::query_as("SELECT v, w FROM waw_computed")
            .fetch_one(&pools.main)
            .await
            .expect("read the restored row");
        assert_eq!(row, (41, 42));
        store.release().await;
    }

    /// Dropping an unreleased store gives up when another session holds a
    /// lock on a base table, instead of hanging the panicking test.
    #[tokio::test]
    async fn dropping_a_store_whose_schema_is_locked_gives_up() {
        let pools = world_pools().await;
        let mut store = Store::new();
        store.capture(0, &pools, &pools).await;
        let base = base_schema(&store);
        let mut holder = pools.main.begin().await.expect("lock holder");
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "LOCK TABLE {} IN ACCESS SHARE MODE",
            qualified(&base, "m0_users")
        )))
        .execute(&mut *holder)
        .await
        .expect("lock a base table");
        let dropped = tokio::task::spawn_blocking(move || drop(store));
        let finished = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, dropped).await;
        holder.rollback().await.expect("release the lock");
        sqlx::raw_sql(sqlx::AssertSqlSafe(drop_statement(&base)))
            .execute(&pools.main)
            .await
            .expect("drop the base schema the store left");
        assert!(
            finished.is_ok(),
            "dropping the store still waited on the lock"
        );
    }

    /// Release drops the schemas of every captured world, as well as the
    /// base schema, once their pools are closed.
    #[tokio::test]
    async fn release_drops_the_captured_world_schemas() {
        let first = world_pools().await;
        let second = world_pools().await;
        let mut store = Store::new();
        store.capture(0, &first, &first).await;
        store.capture(1, &second, &first).await;
        let schemas = [&first.main, &first.firewall, &second.main, &second.firewall].map(schema_of);
        for pool in [&first.main, &first.firewall, &second.main, &second.firewall] {
            pool.close().await;
        }
        store.release().await;
        let observer = sakka_db::test_support::empty_pool().await;
        for schema in &schemas {
            assert!(
                !schema_exists(&observer, schema).await,
                "release left world schema {schema}"
            );
        }
    }

    #[tokio::test]
    async fn a_role_that_may_not_turn_off_triggers_is_refused() {
        let pool = sakka_db::test_support::empty_pool().await;
        let role = format!("waw_plain_{}", uuid::Uuid::new_v4().simple());
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE ROLE {role} NOLOGIN")))
            .execute(&pool)
            .await
            .expect("create a role");
        // Roles belong to the whole cluster and no fixture cleanup removes
        // them, so every step that can panic after CREATE ROLE runs in this
        // task, whose panic is caught, and DROP ROLE always runs.
        let checked = tokio::spawn({
            let options = pool.connect_options();
            let role = role.clone();
            async move {
                // A connection outside the pool, so no pooled connection
                // keeps the role.
                let mut connection = PgConnection::connect_with(&options)
                    .await
                    .expect("database connection");
                sqlx::query(sqlx::AssertSqlSafe(format!("SET ROLE {role}")))
                    .execute(&mut connection)
                    .await
                    .expect("take the role");
                require_replication_role(&mut connection).await;
            }
        })
        .await;
        sqlx::query(sqlx::AssertSqlSafe(format!("DROP ROLE {role}")))
            .execute(&pool)
            .await
            .expect("drop the role");
        let panic = checked
            .expect_err("the check refused the role")
            .into_panic();
        let message = panic
            .downcast_ref::<String>()
            .expect("the check panicked with a message");
        assert!(
            message.contains(&role) && message.contains("superuser"),
            "{message}"
        );
    }

    /// The base pool and the fixture's own pools run one statement at a
    /// time, so each needs one connection. sqlx hands a released connection
    /// back from a spawned task; a pool that may open more starts a second
    /// connection when the next statement comes first, and keeps it idle
    /// until the fixture ends. Eight fixtures run at once, so those idle
    /// connections count against the server's limit eight times.
    #[tokio::test]
    async fn the_base_and_fixture_pools_hold_one_connection_each() {
        use crate::api::write_after_revocation::restore::Worlds;
        use crate::api::write_after_revocation::snapshot::Snapshot;
        use crate::api::write_after_revocation::world::World;

        let mut worlds = Worlds::new();
        let id = worlds.capture(World::build().await).await;
        for _ in 0..2 {
            let world = worlds.restore(id).await;
            Snapshot::take(&world).await;
            Snapshot::take(&world).await;
        }
        let base = worlds.store.base.as_ref().expect("a captured world");
        let fixture = &worlds
            .shared
            .as_ref()
            .expect("PostgreSQL fixture pools")
            .pools;
        let sizes = (base.size(), fixture.main.size(), fixture.firewall.size());
        worlds.release().await;
        assert_eq!(
            sizes,
            (1, 1, 1),
            "connections of the base pool and the fixture's main and firewall pools"
        );
    }
}
