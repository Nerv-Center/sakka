//! SQLite: each world database is an in-memory database held by its pool's
//! one connection. A capture serializes it to an image; a restore opens a new
//! in-memory pool and loads the image into it, which replaces the whole
//! database, FTS tables and `sqlite_sequence` included.

use super::Pools;
use sqlx::sqlite::SqliteOwnedBuf;
use std::path::Path;

/// Nothing outside the captured images: they are plain memory.
pub(super) struct Store;

impl Store {
    pub(super) fn new() -> Self {
        Self
    }

    /// Serialize both databases of `world`. Every restore opens new
    /// databases, so the target's are not needed.
    pub(super) async fn capture(&mut self, _index: usize, world: &Pools, _target: &Pools) -> Base {
        Base {
            main: image(&world.main).await,
            firewall: image(&world.firewall).await,
        }
    }

    pub(super) async fn release(&mut self) {}
}

/// The images of one captured world.
pub(super) struct Base {
    main: Vec<u8>,
    firewall: Vec<u8>,
}

impl Base {
    pub(super) async fn load(&self, pools: &Pools) {
        load(&self.main, &pools.main).await;
        load(&self.firewall, &pools.firewall).await;
    }
}

/// New empty in-memory databases, opened as `target`'s were.
pub(super) async fn open(target: &Pools) -> Pools {
    Pools {
        main: open_like(&target.main).await,
        firewall: open_like(&target.firewall).await,
    }
}

/// None: a restore makes new in-memory databases, which only the run's own
/// pools reach.
pub(super) async fn fixture_pools(_target: &Pools) -> Option<Pools> {
    None
}

async fn image(pool: &sakka_db::Pool) -> Vec<u8> {
    assert_eq!(
        pool.connect_options().get_filename(),
        Path::new(":memory:"),
        "a restorable SQLite world database is in memory"
    );
    assert_eq!(
        pool.options().get_max_connections(),
        1,
        "an in-memory database is only on the one connection that opened it"
    );
    let mut connection = pool.acquire().await.expect("database connection");
    connection
        .serialize(None)
        .await
        .expect("serialize the database")
        .to_vec()
}

/// A new in-memory pool opened with `pool`'s connection options.
async fn open_like(pool: &sakka_db::Pool) -> sakka_db::Pool {
    sakka_db::in_memory_pool_options()
        .connect_with((*pool.connect_options()).clone())
        .await
        .expect("open an in-memory database")
}

async fn load(image: &[u8], pool: &sakka_db::Pool) {
    let image = SqliteOwnedBuf::try_from(image).expect("database image buffer");
    let mut connection = pool.acquire().await.expect("database connection");
    connection
        .deserialize(None, image, false)
        .await
        .expect("load the database image");
}
