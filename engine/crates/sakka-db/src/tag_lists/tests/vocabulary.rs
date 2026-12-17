use super::super::{EditError, IdMap, ListId, edit_list_in, load_snapshot};
use crate::{Pool, begin_write};
use anyhow::anyhow;
use ribotag::{
    Applied, AssignedId, Cardinality, Change, GroupId, Implication, KindId, MemoryStore, Origin,
    Session, Snapshot, TagId, Vocabulary,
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

fn mapped(snapshot: &Snapshot, ids: &IdMap) -> Snapshot {
    let mut snapshot = snapshot.clone();
    for kind in &mut snapshot.kinds {
        kind.id = ids.kind(kind.id);
    }
    for group in &mut snapshot.groups {
        group.id = ids.group(group.id);
        group.kind = ids.kind(group.kind);
        group.parent = group.parent.map(|parent| ids.group(parent));
    }
    for name in &mut snapshot.group_names {
        name.group = ids.group(name.group);
    }
    for tag in &mut snapshot.tags {
        tag.id = ids.tag(tag.id);
        tag.kind = ids.kind(tag.kind);
        tag.group = ids.group(tag.group);
    }
    for name in &mut snapshot.names {
        name.tag = ids.tag(name.tag);
    }
    for name in &mut snapshot.other_names {
        name.tag = ids.tag(name.tag);
    }
    for alias in &mut snapshot.aliases {
        alias.tag = ids.tag(alias.tag);
    }
    for implication in &mut snapshot.implications {
        implication.tag = ids.tag(implication.tag);
        implication.implies = ids.tag(implication.implies);
    }
    snapshot
}

fn canonical(snapshot: Snapshot) -> Snapshot {
    Vocabulary::from_snapshot(snapshot).unwrap().snapshot()
}

#[tokio::test]
async fn write_then_load_matches_memory() {
    let pool = crate::test_support::pool().await;
    pad_ids(&pool).await;
    let list = new_list(&pool, "round trip").await;
    let (returned, ids) = edit(&pool, list, |session| {
        let applied = session.apply(vec![Change::UpsertKind {
            key: "subject".into(),
            sort: 0,
            cardinality: Cardinality::Many,
        }])?;
        let kind = assigned_kind(&applied, 0);
        let applied = session.apply(vec![Change::UpsertGroup {
            key: "subject_unsorted".into(),
            kind,
            parent: None,
            sort: 0,
        }])?;
        let group = assigned_group(&applied, 0);
        let applied = session.apply(vec![
            Change::CreateTag {
                kind,
                group,
                canonical: "kestrel".into(),
                origin: Origin::Curated,
            },
            Change::CreateTag {
                kind,
                group,
                canonical: "bird".into(),
                origin: Origin::Curated,
            },
            Change::CreateTag {
                kind,
                group,
                canonical: "animal".into(),
                origin: Origin::Curated,
            },
        ])?;
        let kestrel = assigned_tag(&applied, 0);
        let bird = assigned_tag(&applied, 1);
        let animal = assigned_tag(&applied, 2);
        session.apply(vec![
            Change::SetName {
                tag: kestrel,
                locale: "en".into(),
                name: "Kestrel".into(),
                origin: Origin::Curated,
            },
            Change::SetName {
                tag: bird,
                locale: "en".into(),
                name: "Bird".into(),
                origin: Origin::Curated,
            },
            Change::SetName {
                tag: animal,
                locale: "en".into(),
                name: "Animal".into(),
                origin: Origin::Curated,
            },
            Change::SetAlias {
                scheme: "danbooru".into(),
                key: "kestrel".into(),
                tag: kestrel,
                origin: Origin::Curated,
            },
            Change::AddOtherName {
                tag: bird,
                locale: "en".into(),
                name: "Avian".into(),
                origin: Origin::Curated,
            },
            Change::AddImplication {
                tag: kestrel,
                implies: animal,
            },
        ])?;
        Ok(session.store().snapshot().clone())
    })
    .await;

    assert_eq!(
        canonical(load(&pool, list).await),
        canonical(mapped(&returned, &ids))
    );
    assert!(returned.tags.iter().any(|tag| ids.tag(tag.id) != tag.id));
}

#[tokio::test]
async fn deleted_tag_id_is_never_reused() {
    let pool = crate::test_support::pool().await;
    let list = new_list(&pool, "never reuse").await;
    let ((_, kestrel, bird), ids) = edit(&pool, list, |session| {
        let applied = session.apply(vec![Change::UpsertKind {
            key: "subject".into(),
            sort: 0,
            cardinality: Cardinality::Many,
        }])?;
        let kind = assigned_kind(&applied, 0);
        let group = session.vocabulary().unsorted_group(kind)?;
        let applied = session.apply(vec![
            Change::CreateTag {
                kind,
                group,
                canonical: "kestrel".into(),
                origin: Origin::Curated,
            },
            Change::CreateTag {
                kind,
                group,
                canonical: "bird".into(),
                origin: Origin::Curated,
            },
        ])?;
        Ok((
            session.store().snapshot().clone(),
            assigned_tag(&applied, 0),
            assigned_tag(&applied, 1),
        ))
    })
    .await;
    let kestrel = ids.tag(kestrel);
    let bird = ids.tag(bird);

    edit(&pool, list, |session| {
        session.apply(vec![Change::DeleteTag { tag: bird }])?;
        Ok(())
    })
    .await;

    let (new_bird, ids) = edit(&pool, list, |session| {
        let kind = session.vocabulary().kind_by_key("subject").unwrap();
        let group = session.vocabulary().unsorted_group(kind).unwrap();
        let applied = session.apply(vec![Change::CreateTag {
            kind,
            group,
            canonical: "bird".into(),
            origin: Origin::Curated,
        }])?;
        Ok(assigned_tag(&applied, 0))
    })
    .await;
    let new_bird = ids.tag(new_bird);
    assert!(new_bird > bird);
    assert!(
        load(&pool, list)
            .await
            .tags
            .iter()
            .all(|tag| tag.id != bird)
    );
    assert!(
        load(&pool, list)
            .await
            .tags
            .iter()
            .any(|tag| tag.id == kestrel)
    );
}

#[tokio::test]
async fn deleting_and_creating_the_same_canonical_in_one_edit_works() {
    let pool = crate::test_support::pool().await;
    let list = new_list(&pool, "replace canonical").await;
    let (first, ids) = edit(&pool, list, |session| {
        let applied = session.apply(vec![Change::UpsertKind {
            key: "subject".into(),
            sort: 0,
            cardinality: Cardinality::Many,
        }])?;
        let kind = assigned_kind(&applied, 0);
        let group = session.vocabulary().unsorted_group(kind)?;
        let applied = session.apply(vec![Change::CreateTag {
            kind,
            group,
            canonical: "bird".into(),
            origin: Origin::Curated,
        }])?;
        Ok(assigned_tag(&applied, 0))
    })
    .await;
    let first = ids.tag(first);

    let (second, ids) = edit(&pool, list, |session| {
        let tag = session
            .vocabulary()
            .tag_by_canonical(session.vocabulary().kind_by_key("subject").unwrap(), "bird")
            .unwrap();
        let kind = session.vocabulary().kind_by_key("subject").unwrap();
        let group = session.vocabulary().unsorted_group(kind).unwrap();
        let applied = session.apply(vec![
            Change::DeleteTag { tag },
            Change::CreateTag {
                kind,
                group,
                canonical: "bird".into(),
                origin: Origin::Curated,
            },
        ])?;
        Ok(assigned_tag(&applied, 1))
    })
    .await;
    let second = ids.tag(second);
    assert_ne!(second, first);
    let loaded = load(&pool, list).await;
    assert_eq!(loaded.tags.len(), 1);
    assert_eq!(loaded.tags[0].canonical, "bird");
    assert_eq!(loaded.tags[0].id, second);
}

#[tokio::test]
async fn merge_writes_what_ribotag_describes() {
    let pool = crate::test_support::pool().await;
    pad_ids(&pool).await;
    let list = new_list(&pool, "merge").await;
    let ((before, crow_memory, raven_memory, bird_memory), first_ids) =
        edit(&pool, list, |session| {
            let applied = session.apply(vec![Change::UpsertKind {
                key: "subject".into(),
                sort: 0,
                cardinality: Cardinality::Many,
            }])?;
            let kind = assigned_kind(&applied, 0);
            let group = session.vocabulary().unsorted_group(kind)?;
            let applied = session.apply(vec![
                Change::CreateTag {
                    kind,
                    group,
                    canonical: "crow".into(),
                    origin: Origin::Curated,
                },
                Change::CreateTag {
                    kind,
                    group,
                    canonical: "raven".into(),
                    origin: Origin::Curated,
                },
                Change::CreateTag {
                    kind,
                    group,
                    canonical: "bird".into(),
                    origin: Origin::Curated,
                },
            ])?;
            let crow = assigned_tag(&applied, 0);
            let raven = assigned_tag(&applied, 1);
            let bird = assigned_tag(&applied, 2);
            session.apply(vec![
                Change::SetName {
                    tag: crow,
                    locale: "en".into(),
                    name: "Crow".into(),
                    origin: Origin::Curated,
                },
                Change::SetName {
                    tag: raven,
                    locale: "en".into(),
                    name: "Raven".into(),
                    origin: Origin::Curated,
                },
                Change::SetAlias {
                    scheme: "birds".into(),
                    key: "crow".into(),
                    tag: crow,
                    origin: Origin::Curated,
                },
                Change::SetAlias {
                    scheme: "birds".into(),
                    key: "raven".into(),
                    tag: raven,
                    origin: Origin::Curated,
                },
                Change::AddImplication {
                    tag: crow,
                    implies: bird,
                },
                Change::AddImplication {
                    tag: raven,
                    implies: bird,
                },
            ])?;
            Ok((session.store().snapshot().clone(), crow, raven, bird))
        })
        .await;
    assert!(before.tags.iter().any(|tag| tag.id == crow_memory));
    assert!(
        before
            .tags
            .iter()
            .any(|tag| first_ids.tag(tag.id) != tag.id)
    );
    let crow = first_ids.tag(crow_memory);
    let raven = first_ids.tag(raven_memory);
    let bird = first_ids.tag(bird_memory);

    let (after, ids) = edit(&pool, list, move |session| {
        session.apply(vec![Change::MergeTag {
            from: crow,
            into: raven,
        }])?;
        Ok(session.store().snapshot().clone())
    })
    .await;
    assert_eq!(
        canonical(load(&pool, list).await),
        canonical(mapped(&after, &ids))
    );
    let alias = load(&pool, list)
        .await
        .aliases
        .into_iter()
        .find(|alias| alias.scheme == "birds" && alias.key == "crow")
        .unwrap();
    assert_eq!(alias.tag, raven);
    assert!(
        load(&pool, list)
            .await
            .tags
            .iter()
            .any(|tag| tag.id == bird)
    );
}

#[tokio::test]
async fn two_lists_do_not_share_rows() {
    let pool = crate::test_support::pool().await;
    let first = new_list(&pool, "first").await;
    let second = new_list(&pool, "second").await;
    edit(&pool, first, |session| {
        let applied = session.apply(vec![Change::UpsertKind {
            key: "subject".into(),
            sort: 0,
            cardinality: Cardinality::Many,
        }])?;
        let kind = assigned_kind(&applied, 0);
        let group = session.vocabulary().unsorted_group(kind)?;
        session.apply(vec![Change::CreateTag {
            kind,
            group,
            canonical: "bird".into(),
            origin: Origin::Curated,
        }])?;
        Ok(())
    })
    .await;
    edit(&pool, second, |session| {
        let applied = session.apply(vec![Change::UpsertKind {
            key: "subject".into(),
            sort: 0,
            cardinality: Cardinality::Many,
        }])?;
        let kind = assigned_kind(&applied, 0);
        let group = session.vocabulary().unsorted_group(kind)?;
        let applied = session.apply(vec![
            Change::CreateTag {
                kind,
                group,
                canonical: "bird".into(),
                origin: Origin::Curated,
            },
            Change::CreateTag {
                kind,
                group,
                canonical: "crow".into(),
                origin: Origin::Curated,
            },
        ])?;
        let bird = assigned_tag(&applied, 0);
        let crow = assigned_tag(&applied, 1);
        session.apply(vec![
            Change::SetGroupName {
                group,
                locale: "en".into(),
                name: "Birds".into(),
            },
            Change::AddOtherName {
                tag: bird,
                locale: "en".into(),
                name: "Avian".into(),
                origin: Origin::Curated,
            },
            Change::SetAlias {
                scheme: "birds".into(),
                key: "bird".into(),
                tag: bird,
                origin: Origin::Curated,
            },
            Change::AddImplication {
                tag: bird,
                implies: crow,
            },
        ])?;
        Ok(())
    })
    .await;
    let before = canonical(load(&pool, second).await);

    edit(&pool, first, |session| {
        let kind = session.vocabulary().kind_by_key("subject").unwrap();
        let group = session.vocabulary().unsorted_group(kind).unwrap();
        let applied = session.apply(vec![Change::CreateTag {
            kind,
            group,
            canonical: "crow".into(),
            origin: Origin::Curated,
        }])?;
        let crow = assigned_tag(&applied, 0);
        let bird = session.vocabulary().tag_by_canonical(kind, "bird").unwrap();
        session.apply(vec![
            Change::SetGroupName {
                group,
                locale: "en".into(),
                name: "Birds".into(),
            },
            Change::AddOtherName {
                tag: crow,
                locale: "en".into(),
                name: "Corvid".into(),
                origin: Origin::Curated,
            },
            Change::SetAlias {
                scheme: "birds".into(),
                key: "crow".into(),
                tag: crow,
                origin: Origin::Curated,
            },
            Change::AddImplication {
                tag: crow,
                implies: bird,
            },
        ])?;
        Ok(())
    })
    .await;

    assert_eq!(canonical(load(&pool, second).await), before);
}

#[tokio::test]
async fn revision_increments_per_edit() {
    let pool = crate::test_support::pool().await;
    let list = new_list(&pool, "revisions").await;
    let revision: i64 = sqlx::query_scalar(crate::sq("SELECT revision FROM tag_lists WHERE id=$1"))
        .bind(list.0)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(revision, 0);

    edit(&pool, list, |session| {
        session.apply(vec![Change::UpsertKind {
            key: "subject".into(),
            sort: 0,
            cardinality: Cardinality::Many,
        }])?;
        Ok(())
    })
    .await;
    edit(&pool, list, |_session| Ok(())).await;
    edit(&pool, list, |session| {
        let kind = session.vocabulary().kind_by_key("subject").unwrap();
        let group = session.vocabulary().unsorted_group(kind).unwrap();
        session.apply(vec![Change::UpsertGroup {
            key: "subject_unsorted".into(),
            kind,
            parent: None,
            sort: i32::MAX,
        }])?;
        assert!(session.vocabulary().group(group).is_some());
        Ok(())
    })
    .await;

    let revision: i64 = sqlx::query_scalar(crate::sq("SELECT revision FROM tag_lists WHERE id=$1"))
        .bind(list.0)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(revision, 3);
}

#[tokio::test]
async fn a_new_group_with_a_new_parent_is_written() {
    let pool = crate::test_support::pool().await;
    pad_ids(&pool).await;
    let list = new_list(&pool, "nested groups").await;
    let ((animals, birds, tag), ids) = edit(&pool, list, |session| {
        let applied = session.apply(vec![Change::UpsertKind {
            key: "subject".into(),
            sort: 0,
            cardinality: Cardinality::Many,
        }])?;
        let kind = assigned_kind(&applied, 0);
        let applied = session.apply(vec![Change::UpsertGroup {
            key: "animals".into(),
            kind,
            parent: None,
            sort: 0,
        }])?;
        let animals = assigned_group(&applied, 0);
        let applied = session.apply(vec![Change::UpsertGroup {
            key: "birds".into(),
            kind,
            parent: Some(animals),
            sort: 0,
        }])?;
        let birds = assigned_group(&applied, 0);
        let applied = session.apply(vec![Change::CreateTag {
            kind,
            group: birds,
            canonical: "bird".into(),
            origin: Origin::Curated,
        }])?;
        Ok((animals, birds, assigned_tag(&applied, 0)))
    })
    .await;
    assert_ne!(ids.tag(tag), tag);
    let loaded = load(&pool, list).await;
    let loaded_birds = loaded
        .groups
        .iter()
        .find(|group| group.key == "birds")
        .unwrap();
    assert_eq!(loaded_birds.parent, Some(ids.group(animals)));
    assert_eq!(loaded_birds.id, ids.group(birds));
}

#[tokio::test]
async fn moved_and_removed_rows_are_written() {
    let pool = crate::test_support::pool().await;
    pad_ids(&pool).await;
    let list = new_list(&pool, "move and remove").await;
    let ((tag, second_group), ids) = edit(&pool, list, |session| {
        let applied = session.apply(vec![Change::UpsertKind {
            key: "subject".into(),
            sort: 0,
            cardinality: Cardinality::Many,
        }])?;
        let kind = assigned_kind(&applied, 0);
        let first_group = session.vocabulary().unsorted_group(kind)?;
        let applied = session.apply(vec![Change::UpsertGroup {
            key: "birds".into(),
            kind,
            parent: None,
            sort: 0,
        }])?;
        let second_group = assigned_group(&applied, 0);
        let applied = session.apply(vec![Change::CreateTag {
            kind,
            group: first_group,
            canonical: "crow".into(),
            origin: Origin::Curated,
        }])?;
        let tag = assigned_tag(&applied, 0);
        session.apply(vec![
            Change::AddOtherName {
                tag,
                locale: "en".into(),
                name: "Corvid".into(),
                origin: Origin::Curated,
            },
            Change::SetAlias {
                scheme: "birds".into(),
                key: "crow".into(),
                tag,
                origin: Origin::Curated,
            },
        ])?;
        Ok((tag, second_group))
    })
    .await;
    assert_ne!(ids.tag(tag), tag);
    let tag = ids.tag(tag);
    let second_group = ids.group(second_group);

    let (after, ids) = edit(&pool, list, move |session| {
        session.apply(vec![
            Change::MoveTag {
                tag,
                group: second_group,
                origin: Origin::Curated,
            },
            Change::RemoveOtherName {
                tag,
                locale: "en".into(),
                name: "Corvid".into(),
            },
            Change::RemoveAlias {
                scheme: "birds".into(),
                key: "crow".into(),
            },
        ])?;
        Ok(session.store().snapshot().clone())
    })
    .await;
    assert_eq!(
        canonical(load(&pool, list).await),
        canonical(mapped(&after, &ids))
    );
}

#[tokio::test]
async fn a_failed_edit_writes_nothing() {
    let pool = crate::test_support::pool().await;
    let list = new_list(&pool, "failed edit").await;
    let before = load(&pool, list).await;
    let before_revision: i64 =
        sqlx::query_scalar(crate::sq("SELECT revision FROM tag_lists WHERE id=$1"))
            .bind(list.0)
            .fetch_one(&pool)
            .await
            .unwrap();

    let mut tx = begin_write(&pool).await.unwrap();
    let result = edit_list_in(&mut tx, list, |session| {
        let applied = session.apply(vec![Change::UpsertKind {
            key: "subject".into(),
            sort: 0,
            cardinality: Cardinality::Many,
        }])?;
        let kind = assigned_kind(&applied, 0);
        let group = session.vocabulary().unsorted_group(kind)?;
        session.apply(vec![Change::CreateTag {
            kind,
            group,
            canonical: "bird".into(),
            origin: Origin::Curated,
        }])?;
        Err::<(), _>(EditError::Database(anyhow!("stop")))
    })
    .await;
    assert!(matches!(result, Err(EditError::Database(_))));
    drop(tx);

    assert_eq!(load(&pool, list).await, before);
    let after_revision: i64 =
        sqlx::query_scalar(crate::sq("SELECT revision FROM tag_lists WHERE id=$1"))
            .bind(list.0)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(after_revision, before_revision);
}

#[tokio::test]
async fn group_names_and_new_parents_are_written() {
    let pool = crate::test_support::pool().await;
    pad_ids(&pool).await;
    let list = new_list(&pool, "group names").await;
    let ((first, kind_memory, _animals_memory, birds_memory, tag_memory), first_ids) =
        edit(&pool, list, |session| {
            let applied = session.apply(vec![Change::UpsertKind {
                key: "subject".into(),
                sort: 0,
                cardinality: Cardinality::Many,
            }])?;
            let kind = assigned_kind(&applied, 0);
            let applied = session.apply(vec![Change::UpsertGroup {
                key: "animals".into(),
                kind,
                parent: None,
                sort: 0,
            }])?;
            let animals = assigned_group(&applied, 0);
            let applied = session.apply(vec![Change::UpsertGroup {
                key: "birds".into(),
                kind,
                parent: Some(animals),
                sort: 0,
            }])?;
            let birds = assigned_group(&applied, 0);
            let applied = session.apply(vec![Change::CreateTag {
                kind,
                group: birds,
                canonical: "bird".into(),
                origin: Origin::Curated,
            }])?;
            let tag = assigned_tag(&applied, 0);
            session.apply(vec![
                Change::SetGroupName {
                    group: animals,
                    locale: "en".into(),
                    name: "Animals".into(),
                },
                Change::SetGroupName {
                    group: birds,
                    locale: "en".into(),
                    name: "Birds".into(),
                },
            ])?;
            Ok((
                session.store().snapshot().clone(),
                kind,
                animals,
                birds,
                tag,
            ))
        })
        .await;
    assert_ne!(first_ids.tag(tag_memory), tag_memory);
    assert_eq!(
        canonical(load(&pool, list).await),
        canonical(mapped(&first, &first_ids))
    );

    let kind = first_ids.kind(kind_memory);
    let birds = first_ids.group(birds_memory);
    let (second, second_ids) = edit(&pool, list, move |session| {
        let applied = session.apply(vec![Change::UpsertGroup {
            key: "corvids".into(),
            kind,
            parent: Some(birds),
            sort: 0,
        }])?;
        let _corvids = assigned_group(&applied, 0);
        let applied = session.apply(vec![Change::UpsertGroup {
            key: "creatures".into(),
            kind,
            parent: None,
            sort: 0,
        }])?;
        let creatures = assigned_group(&applied, 0);
        session.apply(vec![Change::UpsertGroup {
            key: "birds".into(),
            kind,
            parent: Some(creatures),
            sort: 0,
        }])?;
        Ok(session.store().snapshot().clone())
    })
    .await;
    assert_eq!(
        canonical(load(&pool, list).await),
        canonical(mapped(&second, &second_ids))
    );
}

#[tokio::test]
async fn kind_updates_are_written() {
    let pool = crate::test_support::pool().await;
    pad_ids(&pool).await;
    let list = new_list(&pool, "kind updates").await;
    let ((kind_memory, tag_memory), ids) = edit(&pool, list, |session| {
        let applied = session.apply(vec![Change::UpsertKind {
            key: "subject".into(),
            sort: 0,
            cardinality: Cardinality::Many,
        }])?;
        let kind = assigned_kind(&applied, 0);
        let group = session.vocabulary().unsorted_group(kind)?;
        let applied = session.apply(vec![Change::CreateTag {
            kind,
            group,
            canonical: "subject".into(),
            origin: Origin::Curated,
        }])?;
        Ok((kind, assigned_tag(&applied, 0)))
    })
    .await;
    assert_ne!(ids.tag(tag_memory), tag_memory);

    edit(&pool, list, move |session| {
        session.apply(vec![Change::UpsertKind {
            key: "subject".into(),
            sort: 5,
            cardinality: Cardinality::One,
        }])?;
        Ok(())
    })
    .await;

    let loaded = load(&pool, list).await;
    let kind = loaded
        .kinds
        .iter()
        .find(|kind| kind.id == ids.kind(kind_memory))
        .unwrap();
    assert_eq!(kind.sort, 5);
    assert_eq!(kind.cardinality, Cardinality::One);
}

#[tokio::test]
async fn an_edit_of_a_missing_list_is_refused() {
    let pool = crate::test_support::pool().await;
    pad_ids(&pool).await;
    let mut tx = begin_write(&pool).await.unwrap();
    let result = edit_list_in(&mut tx, ListId(999_999), |_session| Ok(())).await;
    assert!(matches!(
        result,
        Err(EditError::UnknownList(ListId(999_999)))
    ));
    drop(tx);
}

#[tokio::test]
async fn concurrent_edits_of_one_list_run_in_turn() {
    let pool = crate::test_support::pool().await;
    pad_ids(&pool).await;
    let list = new_list(&pool, "concurrent edits").await;
    let ((a_memory, b_memory), ids) = edit(&pool, list, |session| {
        let applied = session.apply(vec![Change::UpsertKind {
            key: "subject".into(),
            sort: 0,
            cardinality: Cardinality::Many,
        }])?;
        let kind = assigned_kind(&applied, 0);
        let group = session.vocabulary().unsorted_group(kind)?;
        let applied = session.apply(vec![
            Change::CreateTag {
                kind,
                group,
                canonical: "a".into(),
                origin: Origin::Curated,
            },
            Change::CreateTag {
                kind,
                group,
                canonical: "b".into(),
                origin: Origin::Curated,
            },
        ])?;
        Ok((assigned_tag(&applied, 0), assigned_tag(&applied, 1)))
    })
    .await;
    assert_ne!(ids.tag(a_memory), a_memory);
    let a = ids.tag(a_memory);
    let b = ids.tag(b_memory);

    let mut first = begin_write(&pool).await.unwrap();
    let first_result = edit_list_in(&mut first, list, move |session| {
        session.apply(vec![Change::AddImplication { tag: a, implies: b }])?;
        Ok(())
    })
    .await;
    assert!(first_result.is_ok());

    let second_pool = pool.clone();
    let handle = tokio::spawn(async move {
        let mut second = begin_write(&second_pool).await.unwrap();
        let result = edit_list_in(&mut second, list, move |session| {
            session.apply(vec![Change::AddImplication { tag: b, implies: a }])?;
            Ok(())
        })
        .await;
        if result.is_ok() {
            second.commit().await.unwrap();
        }
        result
    });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(!handle.is_finished());

    first.commit().await.unwrap();
    assert!(handle.await.unwrap().is_err());

    let loaded = load(&pool, list).await;
    assert_eq!(
        loaded.implications,
        vec![Implication { tag: a, implies: b }]
    );
}
