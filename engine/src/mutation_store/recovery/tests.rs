//! Read admission reconciles crashed owners before exposing mutable sources.

use super::*;
use crate::mutation_store::{gate, journal::Journal};

#[tokio::test]
async fn source_read_settles_prior_commit_or_abort_before_returning() {
    for committed in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let pool = sakka_db::test_support::concurrent_pool(tmp.path()).await;
        let path = tmp.path().join("source.typ");
        std::fs::write(&path, b"before").unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        let owner = gate::exclusive(tmp.path()).await.unwrap();
        let mut tx = pool.begin().await.unwrap();
        filesystem_mutations::record(&mut tx, &id).await.unwrap();
        let mut journal = Journal::create(tmp.path(), &id).unwrap();
        journal.write(Path::new("source.typ"), b"after").unwrap();
        if committed {
            tx.commit().await.unwrap();
        } else {
            tx.rollback().await.unwrap();
        }
        drop((journal, owner));
        let reader = read(tmp.path(), &pool).await.unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap(),
            if committed {
                b"after".as_slice()
            } else {
                b"before".as_slice()
            }
        );
        assert!(journal::pending(tmp.path()).unwrap().is_empty());
        assert!(
            tokio::time::timeout(Duration::from_millis(100), gate::exclusive(tmp.path()))
                .await
                .is_err()
        );
        drop(reader);
        tokio::time::timeout(
            sakka_db::test_support::HANG_LIMIT,
            gate::exclusive(tmp.path()),
        )
        .await
        .unwrap()
        .unwrap();
    }
}
