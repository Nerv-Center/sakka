use std::collections::HashSet;

use super::super::{EditError, edit_list_in};
use super::{add_file, assigned_kind, assigned_tag, load, new_builtin_list, new_list, pad_ids};
use crate::tag_lists::kinds::create_kind_in;
use crate::tag_lists::tags::{
    add_alias_in, add_implication_in, create_tag_in, delete_tag_in, merge_tag_in, remove_alias_in,
    remove_implication_in, rename_tag_in,
};
use crate::tag_lists::{Impact, ListImpact, OtherSpaces, list_impact, tag_impact};
use crate::{Pool, begin_write};
use ribotag::{Cardinality, Change, Origin};

async fn setup(
    pool: &Pool,
) -> (
    super::super::ListId,
    ribotag::KindId,
    ribotag::TagId,
    ribotag::TagId,
) {
    pad_ids(pool).await;
    let list = new_list(pool, "tags").await;
    let mut tx = begin_write(pool).await.unwrap();
    let kind = create_kind_in(&mut tx, list, "Bird", Cardinality::Many, "en")
        .await
        .unwrap();
    let crow = create_tag_in(&mut tx, list, kind, "Crow", "en")
        .await
        .unwrap();
    let raven = create_tag_in(&mut tx, list, kind, "Raven", "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    (list, kind, crow, raven)
}

async fn insert_media_tag(
    pool: &Pool,
    filename: &str,
    tag: ribotag::TagId,
    list: super::super::ListId,
) {
    sqlx::query(crate::sq(
        "INSERT INTO media_tags (filename, tag_id, list_id, added_at) VALUES ($1, $2, $3, $4)",
    ))
    .bind(filename)
    .bind(tag.0)
    .bind(list.0)
    .bind(1_i64)
    .execute(pool)
    .await
    .unwrap();
}

async fn revision(pool: &Pool, list: super::super::ListId) -> i64 {
    sqlx::query_scalar(crate::sq("SELECT revision FROM tag_lists WHERE id = $1"))
        .bind(list.0)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn builtin_fixture(
    pool: &Pool,
) -> (
    super::super::ListId,
    ribotag::KindId,
    ribotag::TagId,
    ribotag::TagId,
) {
    pad_ids(pool).await;
    let list = new_builtin_list(pool, "fixture").await;
    let mut tx = begin_write(pool).await.unwrap();
    let ((kind, crow, raven), ids) = edit_list_in(&mut tx, list, |session| {
        let applied = session.apply(vec![Change::UpsertKind {
            key: "rating".into(),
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
        ])?;
        let crow = assigned_tag(&applied, 0);
        let raven = assigned_tag(&applied, 1);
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
        ])?;
        Ok((kind, crow, raven))
    })
    .await
    .unwrap();
    tx.commit().await.unwrap();
    (list, ids.kind(kind), ids.tag(crow), ids.tag(raven))
}

#[tokio::test]
async fn duplicate_tag_name_is_refused() {
    let pool = crate::test_support::pool().await;
    let (list, kind, _crow, other) = setup(&pool).await;
    let mut tx = begin_write(&pool).await.unwrap();
    assert!(matches!(
        create_tag_in(&mut tx, list, kind, "crow", "en").await,
        Err(EditError::NameTaken { .. })
    ));
    drop(tx);
    let mut tx = begin_write(&pool).await.unwrap();
    assert!(matches!(
        rename_tag_in(&mut tx, list, other, "CROW", "en").await,
        Err(EditError::NameTaken { .. })
    ));
    drop(tx);
    let mut tx = begin_write(&pool).await.unwrap();
    assert!(matches!(
        add_alias_in(&mut tx, list, other, "Crow", "en").await,
        Err(EditError::NameTaken { .. })
    ));
    drop(tx);

    let mut tx = begin_write(&pool).await.unwrap();
    add_alias_in(&mut tx, list, other, "Corvid", "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin_write(&pool).await.unwrap();
    assert!(matches!(
        create_tag_in(&mut tx, list, kind, "corvid", "en").await,
        Err(EditError::NameTaken { .. })
    ));
    drop(tx);

    let other_kind = {
        let mut tx = begin_write(&pool).await.unwrap();
        let kind = create_kind_in(&mut tx, list, "Other", Cardinality::Many, "en")
            .await
            .unwrap();
        let tag = create_tag_in(&mut tx, list, kind, "crow", "en")
            .await
            .unwrap();
        tx.commit().await.unwrap();
        tag
    };
    assert_eq!(
        load(&pool, list)
            .await
            .names
            .iter()
            .find(|name| name.tag == other_kind)
            .unwrap()
            .name,
        "crow"
    );
}

#[tokio::test]
async fn alias_round_trip() {
    let pool = crate::test_support::pool().await;
    let (list, _kind, crow, _raven) = setup(&pool).await;
    let mut tx = begin_write(&pool).await.unwrap();
    add_alias_in(&mut tx, list, crow, "Corvid", "en")
        .await
        .unwrap();
    add_alias_in(&mut tx, list, crow, "Corvid", "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let aliases = load(&pool, list).await.other_names;
    assert_eq!(
        aliases
            .iter()
            .filter(|row| row.tag == crow && row.name == "Corvid")
            .count(),
        1
    );

    let mut tx = begin_write(&pool).await.unwrap();
    remove_alias_in(&mut tx, list, crow, "Corvid", "en")
        .await
        .unwrap();
    remove_alias_in(&mut tx, list, crow, "Corvid", "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(
        load(&pool, list)
            .await
            .other_names
            .iter()
            .all(|row| row.name != "Corvid")
    );
}

#[tokio::test]
async fn ids_from_another_list_or_deleted_are_refused() {
    let pool = crate::test_support::pool().await;
    let (list, kind, crow, raven) = setup(&pool).await;
    let other_list = new_list(&pool, "other").await;
    let mut tx = begin_write(&pool).await.unwrap();
    let other_kind = create_kind_in(&mut tx, other_list, "Other", Cardinality::Many, "en")
        .await
        .unwrap();
    let other_tag = create_tag_in(&mut tx, other_list, other_kind, "Other", "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = begin_write(&pool).await.unwrap();
    assert!(matches!(
        create_tag_in(&mut tx, list, other_kind, "Wrong", "en").await,
        Err(EditError::NotInList { what: "kind", .. })
    ));
    drop(tx);
    let mut tx = begin_write(&pool).await.unwrap();
    assert!(matches!(
        rename_tag_in(&mut tx, list, other_tag, "Wrong", "en").await,
        Err(EditError::NotInList { what: "tag", .. })
    ));
    drop(tx);
    let mut tx = begin_write(&pool).await.unwrap();
    assert!(matches!(
        add_implication_in(&mut tx, list, crow, other_tag, "en").await,
        Err(EditError::NotInList { what: "tag", .. })
    ));
    drop(tx);

    let mut tx = begin_write(&pool).await.unwrap();
    delete_tag_in(&mut tx, list, raven, OtherSpaces::Allow)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin_write(&pool).await.unwrap();
    assert!(matches!(
        rename_tag_in(&mut tx, list, raven, "Deleted", "en").await,
        Err(EditError::NotInList { what: "tag", .. })
    ));
    drop(tx);
    let mut tx = begin_write(&pool).await.unwrap();
    let fresh = create_tag_in(&mut tx, list, kind, "Fresh", "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        load(&pool, list)
            .await
            .names
            .iter()
            .find(|name| name.tag == fresh && name.locale == "en")
            .unwrap()
            .name,
        "Fresh"
    );
}

#[tokio::test]
async fn names_are_checked_text() {
    let pool = crate::test_support::pool().await;
    let (list, kind, crow, _raven) = setup(&pool).await;
    let mut tx = begin_write(&pool).await.unwrap();
    let trimmed = create_tag_in(&mut tx, list, kind, "  New Crow  ", "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        load(&pool, list)
            .await
            .names
            .iter()
            .find(|name| name.tag == trimmed && name.locale == "en")
            .unwrap()
            .name,
        "New Crow"
    );

    let invalid = [
        "".to_owned(),
        "   ".to_owned(),
        "a\0b".to_owned(),
        "a\nb".to_owned(),
        "a".repeat(201),
        "-".to_owned(),
        "\u{200B}".to_owned(),
        "\u{202E}abc".to_owned(),
    ];
    for text in &invalid {
        let before = load(&pool, list).await;
        let before_revision = revision(&pool, list).await;
        let mut tx = begin_write(&pool).await.unwrap();
        assert!(matches!(
            create_tag_in(&mut tx, list, kind, text, "en").await,
            Err(EditError::InvalidText { field: "tag name" })
        ));
        tx.commit().await.unwrap();
        assert_eq!(load(&pool, list).await, before);
        assert_eq!(revision(&pool, list).await, before_revision);

        let before = load(&pool, list).await;
        let before_revision = revision(&pool, list).await;
        let mut tx = begin_write(&pool).await.unwrap();
        assert!(matches!(
            rename_tag_in(&mut tx, list, crow, text, "en").await,
            Err(EditError::InvalidText { field: "tag name" })
        ));
        tx.commit().await.unwrap();
        assert_eq!(load(&pool, list).await, before);
        assert_eq!(revision(&pool, list).await, before_revision);

        let before = load(&pool, list).await;
        let before_revision = revision(&pool, list).await;
        let mut tx = begin_write(&pool).await.unwrap();
        assert!(matches!(
            add_alias_in(&mut tx, list, crow, text, "en").await,
            Err(EditError::InvalidText { field: "alias" })
        ));
        tx.commit().await.unwrap();
        assert_eq!(load(&pool, list).await, before);
        assert_eq!(revision(&pool, list).await, before_revision);

        let before = load(&pool, list).await;
        let before_revision = revision(&pool, list).await;
        let mut tx = begin_write(&pool).await.unwrap();
        assert!(matches!(
            create_kind_in(&mut tx, list, text, Cardinality::Many, "en").await,
            Err(EditError::InvalidText { field: "kind name" })
        ));
        tx.commit().await.unwrap();
        assert_eq!(load(&pool, list).await, before);
        assert_eq!(revision(&pool, list).await, before_revision);
    }
}

#[tokio::test]
async fn merge_moves_assignments() {
    let pool = crate::test_support::pool().await;
    let (list, _kind, crow, raven) = setup(&pool).await;
    for filename in ["a/1.png", "b/2.png"] {
        add_file(&pool, filename).await;
        insert_media_tag(&pool, filename, crow, list).await;
    }
    let mut tx = begin_write(&pool).await.unwrap();
    merge_tag_in(&mut tx, list, crow, raven, OtherSpaces::Allow, "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let rows: Vec<(String, i64)> = sqlx::query_as(crate::sq(
        "SELECT filename, tag_id FROM media_tags WHERE list_id = $1 ORDER BY filename",
    ))
    .bind(list.0)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![("a/1.png".into(), raven.0), ("b/2.png".into(), raven.0)]
    );
    assert!(
        load(&pool, list)
            .await
            .tags
            .iter()
            .all(|tag| tag.id != crow)
    );
}

#[tokio::test]
async fn merge_into_tag_the_file_already_has() {
    let pool = crate::test_support::pool().await;
    let (list, _kind, crow, raven) = setup(&pool).await;
    add_file(&pool, "a/1.png").await;
    insert_media_tag(&pool, "a/1.png", crow, list).await;
    insert_media_tag(&pool, "a/1.png", raven, list).await;
    let mut tx = begin_write(&pool).await.unwrap();
    merge_tag_in(&mut tx, list, crow, raven, OtherSpaces::Allow, "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let rows: Vec<(i64,)> = sqlx::query_as(crate::sq(
        "SELECT tag_id FROM media_tags WHERE filename = $1 AND list_id = $2",
    ))
    .bind("a/1.png")
    .bind(list.0)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows, vec![(raven.0,)]);
}

#[tokio::test]
async fn delete_tag_removes_assignments_everywhere() {
    let pool = crate::test_support::pool().await;
    let (list, _kind, crow, raven) = setup(&pool).await;
    let mut tx = begin_write(&pool).await.unwrap();
    add_alias_in(&mut tx, list, crow, "Corvid", "en")
        .await
        .unwrap();
    add_implication_in(&mut tx, list, crow, raven, "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for filename in ["a/1.png", "b/2.png", "3.png"] {
        add_file(&pool, filename).await;
        insert_media_tag(&pool, filename, crow, list).await;
    }
    let mut tx = begin_write(&pool).await.unwrap();
    delete_tag_in(&mut tx, list, crow, OtherSpaces::Allow)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let count: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM media_tags WHERE tag_id = $1",
    ))
    .bind(crow.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 0);
    let loaded = load(&pool, list).await;
    assert!(loaded.tags.iter().all(|tag| tag.id != crow));
    assert!(loaded.other_names.iter().all(|name| name.tag != crow));
    assert!(
        loaded
            .implications
            .iter()
            .all(|edge| edge.tag != crow && edge.implies != crow)
    );
}

#[tokio::test]
async fn impact_counts_match_assignments() {
    let pool = crate::test_support::pool().await;
    let (list, kind, crow, raven) = setup(&pool).await;
    let _bird = {
        let mut tx = begin_write(&pool).await.unwrap();
        let bird = create_tag_in(&mut tx, list, kind, "Bird", "en")
            .await
            .unwrap();
        add_implication_in(&mut tx, list, bird, crow, "en")
            .await
            .unwrap();
        tx.commit().await.unwrap();
        bird
    };
    let files = ["a/1.png", "a/2.png", "b/3.png", "c/4.png", "5.png"];
    for filename in files {
        add_file(&pool, filename).await;
        insert_media_tag(&pool, filename, crow, list).await;
    }
    let mut tx = begin_write(&pool).await.unwrap();
    add_implication_in(&mut tx, list, crow, raven, "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let visible = HashSet::from(["a".to_owned()]);
    let mut conn = pool.acquire().await.unwrap();
    assert_eq!(
        tag_impact(&mut conn, crow, &visible).await.unwrap(),
        Impact {
            visible_items: 3,
            other_items: 2,
            implications: 2,
        }
    );
    drop(conn);

    insert_media_tag(&pool, "b/3.png", raven, list).await;
    let mut conn = pool.acquire().await.unwrap();
    assert_eq!(
        list_impact(&mut conn, list, &visible).await.unwrap(),
        ListImpact {
            tags: 3,
            visible_items: 3,
            other_items: 2,
            other_spaces: 2,
        }
    );
}

#[tokio::test]
async fn merge_refusals() {
    let pool = crate::test_support::pool().await;
    let (list, _kind, crow, _raven) = setup(&pool).await;
    let other_tag = {
        let other_list = new_list(&pool, "other merge list").await;
        let mut tx = begin_write(&pool).await.unwrap();
        let other_kind = create_kind_in(&mut tx, other_list, "Other", Cardinality::Many, "en")
            .await
            .unwrap();
        let other_tag = create_tag_in(&mut tx, other_list, other_kind, "Other", "en")
            .await
            .unwrap();
        tx.commit().await.unwrap();
        other_tag
    };

    let mut tx = begin_write(&pool).await.unwrap();
    assert!(matches!(
        merge_tag_in(&mut tx, list, crow, crow, OtherSpaces::Allow, "en").await,
        Err(EditError::SameTag { id }) if id == crow.0
    ));
    drop(tx);

    let mut tx = begin_write(&pool).await.unwrap();
    assert!(matches!(
        merge_tag_in(&mut tx, list, crow, other_tag, OtherSpaces::Allow, "en").await,
        Err(EditError::NotInList { what: "tag", id }) if id == other_tag.0
    ));
    drop(tx);

    let other = {
        let mut tx = begin_write(&pool).await.unwrap();
        let kind = create_kind_in(&mut tx, list, "Other", Cardinality::Many, "en")
            .await
            .unwrap();
        let tag = create_tag_in(&mut tx, list, kind, "Other", "en")
            .await
            .unwrap();
        tx.commit().await.unwrap();
        tag
    };
    add_file(&pool, "merge/crow.png").await;
    add_file(&pool, "merge/other.png").await;
    insert_media_tag(&pool, "merge/crow.png", crow, list).await;
    insert_media_tag(&pool, "merge/other.png", other, list).await;

    let before: Vec<(String, i64)> = sqlx::query_as(crate::sq(
        "SELECT filename, tag_id FROM media_tags WHERE list_id = $1 ORDER BY filename",
    ))
    .bind(list.0)
    .fetch_all(&pool)
    .await
    .unwrap();
    let mut tx = begin_write(&pool).await.unwrap();
    let refused = merge_tag_in(&mut tx, list, crow, other, OtherSpaces::Allow, "en").await;
    assert!(
        matches!(
            &refused,
            Err(EditError::MergeAcrossKinds { from, into }) if from == "Crow" && into == "Other"
        ),
        "{refused:?}"
    );
    // Read inside the refused merge's own transaction: it wrote nothing.
    let after: Vec<(String, i64)> = sqlx::query_as(crate::sq(
        "SELECT filename, tag_id FROM media_tags WHERE list_id = $1 ORDER BY filename",
    ))
    .bind(list.0)
    .fetch_all(&mut **tx)
    .await
    .unwrap();
    drop(tx);
    assert_eq!(after, before);
}

#[tokio::test]
async fn implication_cycle_is_refused() {
    let pool = crate::test_support::pool().await;
    let (list, _kind, crow, raven) = setup(&pool).await;
    let mut tx = begin_write(&pool).await.unwrap();
    add_implication_in(&mut tx, list, crow, raven, "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = begin_write(&pool).await.unwrap();
    let refused = add_implication_in(&mut tx, list, raven, crow, "en").await;
    assert!(
        matches!(
            &refused,
            Err(EditError::ImplicationCycle { tag, implies }) if tag == "Raven" && implies == "Crow"
        ),
        "{refused:?}"
    );
}

#[tokio::test]
async fn implying_itself_is_refused() {
    let pool = crate::test_support::pool().await;
    let (list, _kind, crow, _raven) = setup(&pool).await;
    let mut tx = begin_write(&pool).await.unwrap();
    let refused = add_implication_in(&mut tx, list, crow, crow, "en").await;
    assert!(
        matches!(&refused, Err(EditError::ImpliesItself { tag }) if tag == "Crow"),
        "{refused:?}"
    );
}

#[tokio::test]
async fn merge_closing_an_implication_cycle_is_refused() {
    let pool = crate::test_support::pool().await;
    let (list, kind, crow, raven) = setup(&pool).await;
    let mut tx = begin_write(&pool).await.unwrap();
    let rook = create_tag_in(&mut tx, list, kind, "Rook", "en")
        .await
        .unwrap();
    add_implication_in(&mut tx, list, crow, rook, "en")
        .await
        .unwrap();
    add_implication_in(&mut tx, list, rook, raven, "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // Raven would take Crow's implication of Rook, which implies Raven.
    let mut tx = begin_write(&pool).await.unwrap();
    let refused = merge_tag_in(&mut tx, list, crow, raven, OtherSpaces::Allow, "en").await;
    assert!(
        matches!(
            &refused,
            Err(EditError::MergeCycle { from, into }) if from == "Crow" && into == "Raven"
        ),
        "{refused:?}"
    );
}

#[tokio::test]
async fn refusals_name_tags_in_the_given_locale() {
    let pool = crate::test_support::pool().await;
    let (list, _kind, crow, raven) = setup(&pool).await;
    let mut tx = begin_write(&pool).await.unwrap();
    rename_tag_in(&mut tx, list, crow, "Krähe", "de")
        .await
        .unwrap();
    add_implication_in(&mut tx, list, crow, raven, "de")
        .await
        .unwrap();
    let other_kind = create_kind_in(&mut tx, list, "Other", Cardinality::Many, "en")
        .await
        .unwrap();
    let other = create_tag_in(&mut tx, list, other_kind, "Other", "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // Crow has a German name; Raven and Other have only English ones.
    let mut tx = begin_write(&pool).await.unwrap();
    let refused = add_implication_in(&mut tx, list, raven, crow, "de").await;
    assert!(
        matches!(
            &refused,
            Err(EditError::ImplicationCycle { tag, implies }) if tag == "Raven" && implies == "Krähe"
        ),
        "{refused:?}"
    );
    drop(tx);

    let mut tx = begin_write(&pool).await.unwrap();
    let refused = merge_tag_in(&mut tx, list, crow, other, OtherSpaces::Allow, "de").await;
    assert!(
        matches!(
            &refused,
            Err(EditError::MergeAcrossKinds { from, into }) if from == "Krähe" && into == "Other"
        ),
        "{refused:?}"
    );
}

#[test]
fn refusal_messages_name_no_ids() {
    let names = |from: &str, into: &str| (from.to_owned(), into.to_owned());
    let (from, into) = names("storm", "calm");
    assert_eq!(
        EditError::MergeAcrossKinds { from, into }.to_string(),
        "\"storm\" and \"calm\" are of different kinds"
    );
    assert_eq!(
        EditError::ImpliesItself {
            tag: "red".to_owned()
        }
        .to_string(),
        "\"red\" cannot imply itself"
    );
    let (tag, implies) = names("red", "blue");
    assert_eq!(
        EditError::ImplicationCycle { tag, implies }.to_string(),
        "\"red\" cannot imply \"blue\", because \"blue\" already implies \"red\""
    );
    let (from, into) = names("crow", "raven");
    assert_eq!(
        EditError::MergeCycle { from, into }.to_string(),
        "merging \"crow\" into \"raven\" would make \"raven\" imply itself"
    );
    assert_eq!(
        EditError::SeveralTagsOfKind { files: 1 }.to_string(),
        "1 file carries two or more tags of this kind"
    );
    assert_eq!(
        EditError::SeveralTagsOfKind { files: 2 }.to_string(),
        "2 files carry two or more tags of this kind"
    );
}

#[tokio::test]
async fn damaged_rows_refuse_edits_with_a_ribotag_error() {
    let pool = crate::test_support::pool().await;
    let (list, _kind, crow, raven) = setup(&pool).await;
    // No write path stores a cycle; only damaged rows hold one.
    for (tag, implies) in [(crow, raven), (raven, crow)] {
        sqlx::query(crate::sq(
            "INSERT INTO list_tag_implications (tag_id, implies_tag_id) VALUES ($1, $2)",
        ))
        .bind(tag.0)
        .bind(implies.0)
        .execute(&pool)
        .await
        .unwrap();
    }

    let mut tx = begin_write(&pool).await.unwrap();
    let refused = rename_tag_in(&mut tx, list, crow, "Rook", "en").await;
    match refused {
        // Ribotag's text names ids, which is why the routes never show it.
        Err(error @ (EditError::Session(_) | EditError::Vocabulary(_))) => {
            assert!(error.to_string().contains("TagId("), "{error}");
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn media_tag_written_during_a_merge_waits_and_fails() {
    let pool = crate::test_support::pool().await;
    let (list, _kind, crow, raven) = setup(&pool).await;
    add_file(&pool, "a/1.png").await;
    add_file(&pool, "a/2.png").await;
    insert_media_tag(&pool, "a/1.png", crow, list).await;

    let mut first = begin_write(&pool).await.unwrap();
    merge_tag_in(&mut first, list, crow, raven, OtherSpaces::Allow, "en")
        .await
        .unwrap();

    let second_pool = pool.clone();
    let handle = tokio::spawn(async move {
        let mut second = begin_write(&second_pool).await.unwrap();
        let result = sqlx::query(crate::sq(
            "INSERT INTO media_tags (filename, tag_id, list_id, added_at)
             VALUES ($1, $2, $3, $4)",
        ))
        .bind("a/2.png")
        .bind(crow.0)
        .bind(list.0)
        .bind(1_i64)
        .execute(&mut **second)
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
    let rows: Vec<(String, i64)> = sqlx::query_as(crate::sq(
        "SELECT filename, tag_id FROM media_tags WHERE list_id = $1 ORDER BY filename",
    ))
    .bind(list.0)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows, vec![("a/1.png".into(), raven.0)]);
}

#[tokio::test]
async fn builtin_list_refuses_structure_changes() {
    let pool = crate::test_support::pool().await;
    let (list, kind, crow, raven) = builtin_fixture(&pool).await;
    let mut tx = begin_write(&pool).await.unwrap();
    assert!(matches!(
        create_kind_in(&mut tx, list, "Other", Cardinality::Many, "en").await,
        Err(EditError::Builtin)
    ));
    assert!(matches!(
        crate::tag_lists::kinds::update_kind_in(&mut tx, list, kind, Default::default(), "en")
            .await,
        Err(EditError::Builtin)
    ));
    assert!(matches!(
        create_tag_in(&mut tx, list, kind, "Other", "en").await,
        Err(EditError::Builtin)
    ));
    assert!(matches!(
        add_implication_in(&mut tx, list, crow, raven, "en").await,
        Err(EditError::Builtin)
    ));
    assert!(matches!(
        remove_implication_in(&mut tx, list, crow, raven).await,
        Err(EditError::Builtin)
    ));
    assert!(matches!(
        merge_tag_in(&mut tx, list, crow, raven, OtherSpaces::Allow, "en").await,
        Err(EditError::Builtin)
    ));
    assert!(matches!(
        delete_tag_in(&mut tx, list, crow, OtherSpaces::Allow).await,
        Err(EditError::Builtin)
    ));
    drop(tx);
}

#[tokio::test]
async fn builtin_list_allows_renames_and_aliases() {
    let pool = crate::test_support::pool().await;
    let (list, _kind, crow, _raven) = builtin_fixture(&pool).await;
    let mut tx = begin_write(&pool).await.unwrap();
    rename_tag_in(&mut tx, list, crow, "Rook", "en")
        .await
        .unwrap();
    add_alias_in(&mut tx, list, crow, "Corvid", "en")
        .await
        .unwrap();
    remove_alias_in(&mut tx, list, crow, "Corvid", "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        load(&pool, list)
            .await
            .names
            .iter()
            .find(|name| name.tag == crow && name.locale == "en")
            .unwrap()
            .name,
        "Rook"
    );
}
