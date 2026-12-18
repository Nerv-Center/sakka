use super::{EditError, IdMap, ListId, edit_list_in, load_snapshot};
use crate::{Pool, begin_write};
use ribotag::{
    Applied, AssignedId, Cardinality, Change, GroupId, KindId, MemoryStore, Origin, Session,
    Snapshot, TagId,
};

async fn new_list(pool: &Pool, name: &str) -> ListId {
    let now = sakka_content::dates::now_seconds();
    let id: i64 = sqlx::query_scalar(crate::sq(
        "INSERT INTO tag_lists (name, created_at, updated_at) VALUES ($1, $2, $2) RETURNING id",
    ))
    .bind(name)
    .bind(now)
    .fetch_one(pool)
    .await
    .unwrap();
    ListId(id)
}

async fn new_builtin_list(pool: &Pool, builtin: &str) -> ListId {
    let now = sakka_content::dates::now_seconds();
    let id: i64 = sqlx::query_scalar(crate::sq(
        "INSERT INTO tag_lists (name, builtin, created_at, updated_at)
         VALUES ($1, $2, $3, $3) RETURNING id",
    ))
    .bind(builtin)
    .bind(builtin)
    .bind(now)
    .fetch_one(pool)
    .await
    .unwrap();
    ListId(id)
}

async fn add_file(pool: &Pool, filename: &str) {
    let row = crate::media::MediaRow {
        filename: filename.to_owned(),
        content_type: "image/png".to_owned(),
        size: 8,
        sha256: format!("sha256-{filename}"),
        uploaded_at: 1,
        uploaded_by: None,
        backend: "local".to_owned(),
        is_private: false,
        probe_json: None,
    };
    crate::media::upsert(pool, &row).await.unwrap();
}

async fn make_space(pool: &Pool, slug: &str) {
    sqlx::query(crate::sq("INSERT INTO spaces (slug, name) VALUES ($1, $2)"))
        .bind(slug)
        .bind(slug)
        .execute(pool)
        .await
        .unwrap();
}

async fn pad_ids(pool: &Pool) {
    let list = new_list(pool, "padding").await;
    edit(pool, list, |session| {
        let applied = session.apply(vec![Change::UpsertKind {
            key: "padding".into(),
            sort: 0,
            cardinality: Cardinality::Many,
        }])?;
        let kind = assigned_kind(&applied, 0);
        session.apply(vec![
            Change::UpsertGroup {
                key: "padding_a".into(),
                kind,
                parent: None,
                sort: 0,
            },
            Change::UpsertGroup {
                key: "padding_b".into(),
                kind,
                parent: None,
                sort: 1,
            },
        ])?;
        let group = session.vocabulary().group_by_key("padding_a").unwrap();
        session.apply(vec![
            Change::CreateTag {
                kind,
                group,
                canonical: "pad1".into(),
                origin: Origin::Curated,
            },
            Change::CreateTag {
                kind,
                group,
                canonical: "pad2".into(),
                origin: Origin::Curated,
            },
            Change::CreateTag {
                kind,
                group,
                canonical: "pad3".into(),
                origin: Origin::Curated,
            },
            Change::CreateTag {
                kind,
                group,
                canonical: "pad4".into(),
                origin: Origin::Curated,
            },
            Change::CreateTag {
                kind,
                group,
                canonical: "pad5".into(),
                origin: Origin::Curated,
            },
            Change::CreateTag {
                kind,
                group,
                canonical: "pad6".into(),
                origin: Origin::Curated,
            },
            Change::CreateTag {
                kind,
                group,
                canonical: "pad7".into(),
                origin: Origin::Curated,
            },
        ])?;
        Ok(())
    })
    .await;
}

async fn edit<T>(
    pool: &Pool,
    list: ListId,
    f: impl FnOnce(&mut Session<MemoryStore>) -> Result<T, EditError>,
) -> (T, IdMap) {
    let mut tx = begin_write(pool).await.unwrap();
    let result = edit_list_in(&mut tx, list, f).await.unwrap();
    tx.commit().await.unwrap();
    result
}

async fn load(pool: &Pool, list: ListId) -> Snapshot {
    let mut conn = pool.acquire().await.unwrap();
    load_snapshot(&mut conn, list).await.unwrap()
}

fn assigned_tag(applied: &Applied, index: usize) -> TagId {
    let Some(AssignedId::Tag(id)) = applied.assigned[index] else {
        panic!("expected tag id, got {:?}", applied.assigned[index]);
    };
    id
}

fn assigned_kind(applied: &Applied, index: usize) -> KindId {
    let Some(AssignedId::Kind(id)) = applied.assigned[index] else {
        panic!("expected kind id, got {:?}", applied.assigned[index]);
    };
    id
}

fn assigned_group(applied: &Applied, index: usize) -> GroupId {
    let Some(AssignedId::Group(id)) = applied.assigned[index] else {
        panic!("expected group id, got {:?}", applied.assigned[index]);
    };
    id
}

mod kinds;
mod lists;
mod media;
mod read;
mod tags;
mod vocabulary;
