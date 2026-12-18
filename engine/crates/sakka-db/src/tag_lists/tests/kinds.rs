use std::collections::HashSet;

use super::{add_file, load, new_list, pad_ids};
use crate::Pool;
use crate::tag_lists::kinds::{create_kind_in, update_kind_in};
use crate::tag_lists::tags::create_tag_in;
use crate::tag_lists::{EditError, KindHue, KindPatch, ListId};
use ribotag::Cardinality;

async fn hue(pool: &Pool, id: i64) -> String {
    sqlx::query_scalar::<_, String>(crate::sq("SELECT hue FROM tag_kinds WHERE id = $1"))
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn new_kind_takes_first_unused_hue() {
    let pool = crate::test_support::pool().await;
    let list = new_list(&pool, "hues").await;

    pad_ids(&pool).await;
    let mut tx = crate::begin_write(&pool).await.unwrap();
    let first = create_kind_in(&mut tx, list, "Subject", Cardinality::Many, "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();

    pad_ids(&pool).await;
    let mut tx = crate::begin_write(&pool).await.unwrap();
    let second = create_kind_in(&mut tx, list, "Format", Cardinality::Many, "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();

    pad_ids(&pool).await;
    let mut tx = crate::begin_write(&pool).await.unwrap();
    let third = create_kind_in(&mut tx, list, "Style", Cardinality::Many, "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(hue(&pool, first.0).await, "grey");
    assert_eq!(hue(&pool, second.0).await, "blue");
    assert_eq!(hue(&pool, third.0).await, "violet");

    let mut tx = crate::begin_write(&pool).await.unwrap();
    update_kind_in(
        &mut tx,
        list,
        second,
        KindPatch {
            hue: Some(KindHue::Teal),
            ..KindPatch::default()
        },
        "en",
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    pad_ids(&pool).await;
    let mut tx = crate::begin_write(&pool).await.unwrap();
    let fourth = create_kind_in(&mut tx, list, "Origin", Cardinality::Many, "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(hue(&pool, second.0).await, "teal");
    assert_eq!(hue(&pool, fourth.0).await, "blue");

    let second_list = new_list(&pool, "all hues").await;
    for name in [
        "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight",
    ] {
        pad_ids(&pool).await;
        let mut tx = crate::begin_write(&pool).await.unwrap();
        create_kind_in(&mut tx, second_list, name, Cardinality::Many, "en")
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    pad_ids(&pool).await;
    let mut tx = crate::begin_write(&pool).await.unwrap();
    let ninth = create_kind_in(&mut tx, second_list, "Nine", Cardinality::Many, "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();

    pad_ids(&pool).await;
    let mut tx = crate::begin_write(&pool).await.unwrap();
    let tenth = create_kind_in(&mut tx, second_list, "Ten", Cardinality::Many, "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(hue(&pool, ninth.0).await, "grey");
    assert_eq!(hue(&pool, tenth.0).await, "blue");
}

#[tokio::test]
async fn kind_key_survives_rename() {
    let pool = crate::test_support::pool().await;
    pad_ids(&pool).await;
    let list = new_list(&pool, "rename kind").await;
    let mut tx = crate::begin_write(&pool).await.unwrap();
    let kind = create_kind_in(&mut tx, list, "Art Style", Cardinality::Many, "en")
        .await
        .unwrap();
    update_kind_in(
        &mut tx,
        list,
        kind,
        KindPatch {
            name: Some("Look".into()),
            ..KindPatch::default()
        },
        "en",
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let key: String = sqlx::query_scalar(crate::sq("SELECT key FROM tag_kinds WHERE id = $1"))
        .bind(kind.0)
        .fetch_one(&pool)
        .await
        .unwrap();
    let name: String = sqlx::query_scalar(crate::sq(
        "SELECT name FROM tag_kind_names WHERE kind_id = $1 AND locale = $2",
    ))
    .bind(kind.0)
    .bind("en")
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(key, "art_style");
    assert_eq!(name, "Look");
}

#[test]
fn kind_key_rules() {
    assert_eq!(
        super::super::kinds::kind_key("Café Noir", &HashSet::new()),
        "caf_noir"
    );
    assert_eq!(
        super::super::kinds::kind_key("!!!", &HashSet::new()),
        "kind"
    );
    let taken = HashSet::from(["art_style".to_owned()]);
    assert_eq!(
        super::super::kinds::kind_key("Art style", &taken),
        "art_style_2"
    );
    assert_eq!(
        super::super::kinds::kind_key(&"a".repeat(100), &HashSet::new())
            .chars()
            .count(),
        48
    );
}

#[tokio::test]
async fn duplicate_kind_name_is_refused() {
    let pool = crate::test_support::pool().await;
    pad_ids(&pool).await;
    let list = new_list(&pool, "duplicate kind").await;
    let mut tx = crate::begin_write(&pool).await.unwrap();
    create_kind_in(&mut tx, list, "Art Style", Cardinality::Many, "en")
        .await
        .unwrap();
    let result = create_kind_in(&mut tx, list, "art style", Cardinality::Many, "en").await;
    assert!(matches!(result, Err(EditError::NameTaken { .. })));
}

#[tokio::test]
async fn update_kind_refuses_a_taken_name() {
    let pool = crate::test_support::pool().await;
    pad_ids(&pool).await;
    let list = new_list(&pool, "taken kind name").await;
    let mut tx = crate::begin_write(&pool).await.unwrap();
    let art = create_kind_in(&mut tx, list, "Art", Cardinality::Many, "en")
        .await
        .unwrap();
    let look = create_kind_in(&mut tx, list, "Look", Cardinality::Many, "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = crate::begin_write(&pool).await.unwrap();
    let result = update_kind_in(
        &mut tx,
        list,
        look,
        KindPatch {
            name: Some("art".into()),
            ..KindPatch::default()
        },
        "en",
    )
    .await;
    assert!(matches!(result, Err(EditError::NameTaken { .. })));
    drop(tx);
    assert_eq!(hue(&pool, art.0).await, "grey");
}

#[tokio::test]
async fn kind_cardinality_is_written() {
    let pool = crate::test_support::pool().await;
    pad_ids(&pool).await;
    let list = new_list(&pool, "cardinality").await;
    let mut tx = crate::begin_write(&pool).await.unwrap();
    let kind = create_kind_in(&mut tx, list, "Subject", Cardinality::Many, "en")
        .await
        .unwrap();
    update_kind_in(
        &mut tx,
        list,
        kind,
        KindPatch {
            cardinality: Some(Cardinality::One),
            ..KindPatch::default()
        },
        "en",
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let loaded = load(&pool, list).await;
    let row = loaded.kinds.iter().find(|row| row.id == kind).unwrap();
    assert_eq!(row.key, "subject");
    assert_eq!(row.cardinality, Cardinality::One);
}

#[tokio::test]
async fn concurrent_kind_creates_get_distinct_keys_and_hues() {
    let pool = crate::test_support::pool().await;
    pad_ids(&pool).await;
    let list = new_list(&pool, "concurrent kinds").await;

    let mut first = crate::begin_write(&pool).await.unwrap();
    let first_kind = create_kind_in(&mut first, list, "Art", Cardinality::One, "en")
        .await
        .unwrap();

    let second_pool = pool.clone();
    let handle = tokio::spawn(async move {
        let mut second = crate::begin_write(&second_pool).await.unwrap();
        let result = create_kind_in(&mut second, list, "Art", Cardinality::One, "de").await;
        if result.is_ok() {
            second.commit().await.unwrap();
        }
        result
    });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(!handle.is_finished());

    first.commit().await.unwrap();
    let second_kind = handle.await.unwrap().unwrap();

    let loaded = load(&pool, list).await;
    assert_eq!(loaded.kinds.len(), 2);
    let first_loaded = loaded
        .kinds
        .iter()
        .find(|kind| kind.id == first_kind)
        .unwrap();
    let second_loaded = loaded
        .kinds
        .iter()
        .find(|kind| kind.id == second_kind)
        .unwrap();
    assert_eq!(first_loaded.key, "art");
    assert_eq!(first_loaded.cardinality, Cardinality::One);
    assert_eq!(second_loaded.key, "art_2");
    assert_eq!(second_loaded.cardinality, Cardinality::One);
    assert_eq!(hue(&pool, first_kind.0).await, "grey");
    assert_eq!(hue(&pool, second_kind.0).await, "blue");
    let names: Vec<(i64, String, String)> = sqlx::query_as(crate::sq(
        "SELECT kind_id, locale, name FROM tag_kind_names WHERE kind_id IN ($1, $2)
         ORDER BY kind_id, locale",
    ))
    .bind(first_kind.0)
    .bind(second_kind.0)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        names,
        vec![
            (first_kind.0, "en".into(), "Art".into()),
            (second_kind.0, "de".into(), "Art".into()),
        ]
    );
}

async fn two_tag_kind(pool: &Pool) -> (ListId, ribotag::KindId, ribotag::TagId, ribotag::TagId) {
    let list = new_list(pool, "narrow").await;
    let mut tx = crate::begin_write(pool).await.unwrap();
    let kind = create_kind_in(&mut tx, list, "Subject", Cardinality::Many, "en")
        .await
        .unwrap();
    let first = create_tag_in(&mut tx, list, kind, "First", "en")
        .await
        .unwrap();
    let second = create_tag_in(&mut tx, list, kind, "Second", "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    (list, kind, first, second)
}

async fn tag_file(pool: &Pool, filename: &str, list: ListId, tags: &[ribotag::TagId]) {
    add_file(pool, filename).await;
    for tag in tags {
        sqlx::query(crate::sq(
            "INSERT INTO media_tags (filename, tag_id, list_id, added_at) VALUES ($1, $2, $3, 1)",
        ))
        .bind(filename)
        .bind(tag.0)
        .bind(list.0)
        .execute(pool)
        .await
        .unwrap();
    }
}

fn narrow() -> KindPatch {
    KindPatch {
        name: None,
        cardinality: Some(Cardinality::One),
        hue: None,
    }
}

async fn cardinality(pool: &Pool, kind: ribotag::KindId) -> String {
    sqlx::query_scalar(crate::sq("SELECT cardinality FROM tag_kinds WHERE id = $1"))
        .bind(kind.0)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn narrowing_kind_refused_with_file_count() {
    let pool = crate::test_support::pool().await;
    let (list, kind, first, second) = two_tag_kind(&pool).await;
    tag_file(&pool, "a.png", list, &[first, second]).await;
    tag_file(&pool, "b.png", list, &[first, second]).await;
    tag_file(&pool, "c.png", list, &[first]).await;
    let mut tx = crate::begin_write(&pool).await.unwrap();
    let result = update_kind_in(&mut tx, list, kind, narrow(), "en").await;
    assert!(
        matches!(result, Err(EditError::SeveralTagsOfKind { files: 2 })),
        "{result:?}"
    );
    drop(tx);
    assert_eq!(cardinality(&pool, kind).await, "many");
}

#[tokio::test]
async fn narrowing_kind_allowed_when_each_file_has_one() {
    let pool = crate::test_support::pool().await;
    let (list, kind, first, second) = two_tag_kind(&pool).await;
    tag_file(&pool, "a.png", list, &[first]).await;
    tag_file(&pool, "b.png", list, &[second]).await;
    let mut tx = crate::begin_write(&pool).await.unwrap();
    update_kind_in(&mut tx, list, kind, narrow(), "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(cardinality(&pool, kind).await, "one");
}
