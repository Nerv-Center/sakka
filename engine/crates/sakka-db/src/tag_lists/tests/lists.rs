use super::{add_file, make_space};
use crate::tag_lists::kinds::{create_kind_in, update_kind_in};
use crate::tag_lists::lists::{
    add_to_space_in, create_list_in, delete_list_in, offer_in, remove_from_space_in,
    rename_list_in, set_icon_in, set_offered_to_all_in, withdraw_in,
};
use crate::tag_lists::tags::{
    add_alias_in, add_implication_in, create_tag_in, delete_tag_in, merge_tag_in, rename_tag_in,
};
use crate::tag_lists::{EditError, OtherSpaces, Owner, other_spaces_using, rating_list};
use crate::{Pool, begin_write};
use ribotag::Cardinality;

async fn owned_list(pool: &Pool, owner: Owner, name: &str) -> super::super::ListId {
    let mut tx = begin_write(pool).await.unwrap();
    let list = create_list_in(&mut tx, &owner, name, "en").await.unwrap();
    tx.commit().await.unwrap();
    list
}

async fn tag(pool: &Pool, list: super::super::ListId, name: &str) -> ribotag::TagId {
    let mut tx = begin_write(pool).await.unwrap();
    let kind = create_kind_in(&mut tx, list, "Subject", Cardinality::Many, "en")
        .await
        .unwrap();
    let tag = create_tag_in(&mut tx, list, kind, name, "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    tag
}

async fn insert_media_tag(
    pool: &Pool,
    filename: &str,
    tag: ribotag::TagId,
    list: super::super::ListId,
) {
    sqlx::query(crate::sq(
        "INSERT INTO media_tags (filename, tag_id, list_id, added_at)
         VALUES ($1, $2, $3, 1)",
    ))
    .bind(filename)
    .bind(tag.0)
    .bind(list.0)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn rating_exists_once() {
    let pool = crate::test_support::pool().await;
    let count: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM tag_lists WHERE builtin = 'rating'",
    ))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 1);
    let row: (String, String, Option<String>) = sqlx::query_as(crate::sq(
        "SELECT name, icon, owner_space FROM tag_lists WHERE builtin = 'rating'",
    ))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row, ("Rating".into(), "star".into(), None));
    let kind: (String, String) = sqlx::query_as(crate::sq(
        "SELECT k.key, k.cardinality FROM tag_kinds k
         JOIN tag_lists l ON l.id = k.list_id WHERE l.builtin = 'rating'",
    ))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(kind, ("rating".into(), "one".into()));
    let names: Vec<(String, String)> = sqlx::query_as(crate::sq(
        "SELECT t.canonical, n.name FROM list_tags t
         JOIN tag_lists l ON l.id = t.list_id
         JOIN list_tag_names n ON n.tag_id = t.id
         WHERE l.builtin = 'rating' AND n.locale = 'en'
         ORDER BY t.id",
    ))
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        names,
        vec![
            ("general".into(), "General".into()),
            ("sensitive".into(), "Sensitive".into()),
            ("questionable".into(), "Questionable".into()),
            ("explicit".into(), "Explicit".into()),
        ]
    );
    crate::tag_lists::rating::ensure(&pool).await.unwrap();
    let count: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM tag_lists WHERE builtin = 'rating'",
    ))
    .fetch_one(&pool)
    .await
    .unwrap();
    let tags: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM list_tags t JOIN tag_lists l ON l.id = t.list_id
         WHERE l.builtin = 'rating'",
    ))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((count, tags), (1, 4));
}

#[tokio::test]
async fn site_locale_falls_back_to_en() {
    let pool = crate::test_support::pool().await;
    assert_eq!(crate::tag_lists::site_locale(&pool).await.unwrap(), "en");
    crate::settings::set(&pool, crate::settings::SITE_LOCALE, "  ")
        .await
        .unwrap();
    assert_eq!(crate::tag_lists::site_locale(&pool).await.unwrap(), "en");
    crate::settings::set(&pool, crate::settings::SITE_LOCALE, "en-US")
        .await
        .unwrap();
    assert_eq!(crate::tag_lists::site_locale(&pool).await.unwrap(), "en-us");
    crate::settings::set(&pool, crate::settings::SITE_LOCALE, &"x".repeat(36))
        .await
        .unwrap();
    assert_eq!(crate::tag_lists::site_locale(&pool).await.unwrap(), "en");
    crate::settings::set(&pool, crate::settings::SITE_LOCALE, "e\u{7}n")
        .await
        .unwrap();
    assert_eq!(crate::tag_lists::site_locale(&pool).await.unwrap(), "en");
}

#[tokio::test]
async fn ensure_survives_invalid_site_locale() {
    let pool = crate::test_support::pool().await;
    sqlx::query(crate::sq("DELETE FROM tag_lists WHERE builtin = 'rating'"))
        .execute(&pool)
        .await
        .unwrap();
    crate::settings::set(&pool, crate::settings::SITE_LOCALE, &"x".repeat(36))
        .await
        .unwrap();
    crate::tag_lists::rating::ensure(&pool).await.unwrap();
    let list: i64 = sqlx::query_scalar(crate::sq(
        "SELECT id FROM tag_lists WHERE builtin = 'rating'",
    ))
    .fetch_one(&pool)
    .await
    .unwrap();
    let name: String = sqlx::query_scalar(crate::sq(
        "SELECT n.name FROM list_tags t
         JOIN list_tag_names n ON n.tag_id = t.id
         WHERE t.list_id = $1 AND t.canonical = 'general' AND n.locale = 'en'",
    ))
    .bind(list)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(name, "General");
}

#[tokio::test]
async fn new_list_starts_with_general() {
    let pool = crate::test_support::pool().await;
    make_space(&pool, "a").await;
    let list = owned_list(&pool, Owner::Space("a".into()), "Subjects").await;
    let row: (String, String, String, String) = sqlx::query_as(crate::sq(
        "SELECT k.key, k.hue, k.cardinality, n.name
         FROM tag_kinds k JOIN tag_kind_names n ON n.kind_id = k.id
         WHERE k.list_id = $1 AND n.locale = 'en'",
    ))
    .bind(list.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        row,
        (
            "general".into(),
            "grey".into(),
            "many".into(),
            "General".into()
        )
    );
    let icon: String = sqlx::query_scalar(crate::sq("SELECT icon FROM tag_lists WHERE id = $1"))
        .bind(list.0)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(icon, "tag-group");
}

#[tokio::test]
async fn set_icon_takes_only_the_24() {
    let pool = crate::test_support::pool().await;
    let list = owned_list(&pool, Owner::Instance, "Icons").await;
    let mut tx = begin_write(&pool).await.unwrap();
    set_icon_in(&mut tx, list, "star").await.unwrap();
    assert!(matches!(
        set_icon_in(&mut tx, list, "rocket").await,
        Err(EditError::InvalidText { field: "icon" })
    ));
    tx.commit().await.unwrap();
    let icon: String = sqlx::query_scalar(crate::sq("SELECT icon FROM tag_lists WHERE id = $1"))
        .bind(list.0)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(icon, "star");
}

#[tokio::test]
async fn other_spaces_using_counts_attachments_hidden_tags_and_root() {
    let pool = crate::test_support::pool().await;
    for space in ["a", "b", "c"] {
        make_space(&pool, space).await;
    }
    let list = owned_list(&pool, Owner::Space("a".into()), "Shared").await;
    let shared = tag(&pool, list, "X").await;
    let mut tx = begin_write(&pool).await.unwrap();
    offer_in(&mut tx, list, "b").await.unwrap();
    add_to_space_in(&mut tx, list, "b", None).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        other_spaces_using(&mut pool.acquire().await.unwrap(), list)
            .await
            .unwrap(),
        1
    );
    let mut tx = begin_write(&pool).await.unwrap();
    offer_in(&mut tx, list, "c").await.unwrap();
    add_to_space_in(&mut tx, list, "c", None).await.unwrap();
    tx.commit().await.unwrap();
    add_file(&pool, "c/x.png").await;
    insert_media_tag(&pool, "c/x.png", shared, list).await;
    let mut tx = begin_write(&pool).await.unwrap();
    remove_from_space_in(&mut tx, list, "c").await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        other_spaces_using(&mut pool.acquire().await.unwrap(), list)
            .await
            .unwrap(),
        2
    );
    add_file(&pool, "y.png").await;
    insert_media_tag(&pool, "y.png", shared, list).await;
    assert_eq!(
        other_spaces_using(&mut pool.acquire().await.unwrap(), list)
            .await
            .unwrap(),
        3
    );
    add_file(&pool, "a/z.png").await;
    insert_media_tag(&pool, "a/z.png", shared, list).await;
    assert_eq!(
        other_spaces_using(&mut pool.acquire().await.unwrap(), list)
            .await
            .unwrap(),
        3
    );

    let instance = owned_list(&pool, Owner::Instance, "Instance").await;
    let instance_tag = tag(&pool, instance, "Root").await;
    add_file(&pool, "instance.png").await;
    insert_media_tag(&pool, "instance.png", instance_tag, instance).await;
    assert_eq!(
        other_spaces_using(&mut pool.acquire().await.unwrap(), instance)
            .await
            .unwrap(),
        0
    );
    let mut tx = begin_write(&pool).await.unwrap();
    offer_in(&mut tx, instance, "c").await.unwrap();
    add_to_space_in(&mut tx, instance, "c", None).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        other_spaces_using(&mut pool.acquire().await.unwrap(), instance)
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn space_cannot_add_unoffered_list() {
    let pool = crate::test_support::pool().await;
    make_space(&pool, "a").await;
    make_space(&pool, "b").await;
    let list = owned_list(&pool, Owner::Space("a".into()), "Shared").await;
    let mut tx = begin_write(&pool).await.unwrap();
    assert!(matches!(
        add_to_space_in(&mut tx, list, "b", None).await,
        Err(EditError::NotOffered)
    ));
    offer_in(&mut tx, list, "b").await.unwrap();
    add_to_space_in(&mut tx, list, "b", None).await.unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn owner_space_cannot_offer_add_or_remove_its_list() {
    let pool = crate::test_support::pool().await;
    make_space(&pool, "a").await;
    let list = owned_list(&pool, Owner::Space("a".into()), "Owned").await;
    let mut tx = begin_write(&pool).await.unwrap();
    assert!(matches!(
        offer_in(&mut tx, list, "a").await,
        Err(EditError::OwnerSpace)
    ));
    assert!(matches!(
        add_to_space_in(&mut tx, list, "a", None).await,
        Err(EditError::OwnerSpace)
    ));
    assert!(matches!(
        remove_from_space_in(&mut tx, list, "a").await,
        Err(EditError::OwnerSpace)
    ));
    drop(tx);
}

#[tokio::test]
async fn withdraw_removes_attachment() {
    let pool = crate::test_support::pool().await;
    make_space(&pool, "a").await;
    make_space(&pool, "b").await;
    let list = owned_list(&pool, Owner::Space("a".into()), "Shared").await;
    let tag = tag(&pool, list, "X").await;
    let mut tx = begin_write(&pool).await.unwrap();
    offer_in(&mut tx, list, "b").await.unwrap();
    add_to_space_in(&mut tx, list, "b", None).await.unwrap();
    tx.commit().await.unwrap();
    add_file(&pool, "b/x.png").await;
    insert_media_tag(&pool, "b/x.png", tag, list).await;
    let mut tx = begin_write(&pool).await.unwrap();
    withdraw_in(&mut tx, list, "b").await.unwrap();
    tx.commit().await.unwrap();
    let attachment: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM tag_list_attachments WHERE list_id = $1 AND space = 'b'",
    ))
    .bind(list.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    let media: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM media_tags WHERE filename = 'b/x.png'",
    ))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((attachment, media), (0, 1));
}

#[tokio::test]
async fn offered_to_all_off_keeps_individual_offers() {
    let pool = crate::test_support::pool().await;
    for space in ["b", "c"] {
        make_space(&pool, space).await;
    }
    let list = owned_list(&pool, Owner::Instance, "Shared").await;
    let mut tx = begin_write(&pool).await.unwrap();
    set_offered_to_all_in(&mut tx, list, true).await.unwrap();
    add_to_space_in(&mut tx, list, "b", None).await.unwrap();
    offer_in(&mut tx, list, "c").await.unwrap();
    add_to_space_in(&mut tx, list, "c", None).await.unwrap();
    set_offered_to_all_in(&mut tx, list, false).await.unwrap();
    tx.commit().await.unwrap();
    let spaces: Vec<String> = sqlx::query_scalar(crate::sq(
        "SELECT space FROM tag_list_attachments WHERE list_id = $1 ORDER BY space",
    ))
    .bind(list.0)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(spaces, vec!["c"]);
    let owner_list = owned_list(&pool, Owner::Space("b".into()), "Owned").await;
    let mut tx = begin_write(&pool).await.unwrap();
    assert!(matches!(
        set_offered_to_all_in(&mut tx, owner_list, true).await,
        Err(EditError::InstanceListOnly)
    ));
    drop(tx);
}

#[tokio::test]
async fn withdraw_keeps_attachment_while_offered_to_all() {
    let pool = crate::test_support::pool().await;
    make_space(&pool, "b").await;
    let list = owned_list(&pool, Owner::Instance, "Shared").await;
    let mut tx = begin_write(&pool).await.unwrap();
    set_offered_to_all_in(&mut tx, list, true).await.unwrap();
    offer_in(&mut tx, list, "b").await.unwrap();
    add_to_space_in(&mut tx, list, "b", None).await.unwrap();
    withdraw_in(&mut tx, list, "b").await.unwrap();
    tx.commit().await.unwrap();
    let attachment: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM tag_list_attachments WHERE list_id = $1 AND space = 'b'",
    ))
    .bind(list.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(attachment, 1);
}

#[tokio::test]
async fn rating_cannot_be_deleted_or_removed() {
    let pool = crate::test_support::pool().await;
    make_space(&pool, "b").await;
    let list = rating_list(&mut pool.acquire().await.unwrap())
        .await
        .unwrap();
    let checks = [
        "delete", "remove", "add", "offer", "withdraw", "all", "rename", "icon",
    ];
    for check in checks {
        let mut tx = begin_write(&pool).await.unwrap();
        let result = match check {
            "delete" => delete_list_in(&mut tx, list, OtherSpaces::Allow).await,
            "remove" => remove_from_space_in(&mut tx, list, "b").await,
            "add" => add_to_space_in(&mut tx, list, "b", None).await,
            "offer" => offer_in(&mut tx, list, "b").await,
            "withdraw" => withdraw_in(&mut tx, list, "b").await,
            "all" => set_offered_to_all_in(&mut tx, list, true).await,
            "rename" => rename_list_in(&mut tx, list, "Nope").await,
            "icon" => set_icon_in(&mut tx, list, "star").await,
            _ => unreachable!(),
        };
        assert!(matches!(result, Err(EditError::Builtin)), "{check}");
        drop(tx);
    }
    let count: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM tag_lists WHERE builtin = 'rating'",
    ))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn rating_refuses_new_tags_merge_delete_and_kinds() {
    let pool = crate::test_support::pool().await;
    let list = rating_list(&mut pool.acquire().await.unwrap())
        .await
        .unwrap();
    let kind: i64 = sqlx::query_scalar(crate::sq("SELECT id FROM tag_kinds WHERE list_id = $1"))
        .bind(list.0)
        .fetch_one(&pool)
        .await
        .unwrap();
    let tags: Vec<i64> = sqlx::query_scalar(crate::sq(
        "SELECT id FROM list_tags WHERE list_id = $1 ORDER BY id LIMIT 2",
    ))
    .bind(list.0)
    .fetch_all(&pool)
    .await
    .unwrap();
    let mut tx = begin_write(&pool).await.unwrap();
    assert!(matches!(
        create_tag_in(&mut tx, list, ribotag::KindId(kind), "New", "en").await,
        Err(EditError::Builtin)
    ));
    assert!(matches!(
        merge_tag_in(
            &mut tx,
            list,
            ribotag::TagId(tags[0]),
            ribotag::TagId(tags[1]),
            OtherSpaces::Allow,
            "en",
        )
        .await,
        Err(EditError::Builtin)
    ));
    assert!(matches!(
        delete_tag_in(&mut tx, list, ribotag::TagId(tags[0]), OtherSpaces::Allow,).await,
        Err(EditError::Builtin)
    ));
    assert!(matches!(
        create_kind_in(&mut tx, list, "Other", Cardinality::Many, "en").await,
        Err(EditError::Builtin)
    ));
    assert!(matches!(
        update_kind_in(
            &mut tx,
            list,
            ribotag::KindId(kind),
            Default::default(),
            "en",
        )
        .await,
        Err(EditError::Builtin)
    ));
    drop(tx);
}

#[tokio::test]
async fn rating_tags_can_be_renamed() {
    let pool = crate::test_support::pool().await;
    let list = rating_list(&mut pool.acquire().await.unwrap())
        .await
        .unwrap();
    let tag: i64 = sqlx::query_scalar(crate::sq(
        "SELECT id FROM list_tags WHERE list_id = $1 AND canonical = 'general'",
    ))
    .bind(list.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    let mut tx = begin_write(&pool).await.unwrap();
    rename_tag_in(&mut tx, list, ribotag::TagId(tag), "Overall", "en")
        .await
        .unwrap();
    add_alias_in(&mut tx, list, ribotag::TagId(tag), "All", "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let name: String = sqlx::query_scalar(crate::sq(
        "SELECT name FROM list_tag_names WHERE tag_id = $1 AND locale = 'en'",
    ))
    .bind(tag)
    .fetch_one(&pool)
    .await
    .unwrap();
    let alias: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM list_tag_other_names WHERE tag_id = $1 AND name = 'All'",
    ))
    .bind(tag)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((name, alias), ("Overall".into(), 1));
}

#[tokio::test]
async fn deleted_space_hands_shared_list_to_instance() {
    let pool = crate::test_support::pool().await;
    make_space(&pool, "a").await;
    make_space(&pool, "b").await;
    let first = owned_list(&pool, Owner::Space("a".into()), "Shared").await;
    let second = owned_list(&pool, Owner::Space("a".into()), "Private").await;
    let tag = tag(&pool, first, "X").await;
    let mut tx = begin_write(&pool).await.unwrap();
    offer_in(&mut tx, first, "b").await.unwrap();
    add_to_space_in(&mut tx, first, "b", None).await.unwrap();
    tx.commit().await.unwrap();
    add_file(&pool, "b/x.png").await;
    insert_media_tag(&pool, "b/x.png", tag, first).await;
    crate::spaces::delete(&pool, "a").await.unwrap();
    let owner: Option<String> =
        sqlx::query_scalar(crate::sq("SELECT owner_space FROM tag_lists WHERE id = $1"))
            .bind(first.0)
            .fetch_one(&pool)
            .await
            .unwrap();
    let second_exists: i64 =
        sqlx::query_scalar(crate::sq("SELECT COUNT(*) FROM tag_lists WHERE id = $1"))
            .bind(second.0)
            .fetch_one(&pool)
            .await
            .unwrap();
    let attachment: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM tag_list_attachments
         WHERE list_id = $1 AND space = 'b'",
    ))
    .bind(first.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    let media: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM media_tags WHERE filename = 'b/x.png'",
    ))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((owner, second_exists, attachment, media), (None, 0, 1, 1));
}

#[tokio::test]
async fn delete_list_removes_everything() {
    let pool = crate::test_support::pool().await;
    make_space(&pool, "b").await;
    let list = owned_list(&pool, Owner::Instance, "Delete me").await;
    let first = tag(&pool, list, "First").await;
    let mut tx = begin_write(&pool).await.unwrap();
    let kind = create_kind_in(&mut tx, list, "Other", Cardinality::Many, "en")
        .await
        .unwrap();
    let second = create_tag_in(&mut tx, list, kind, "Second", "en")
        .await
        .unwrap();
    add_alias_in(&mut tx, list, first, "One", "en")
        .await
        .unwrap();
    add_implication_in(&mut tx, list, first, second, "en")
        .await
        .unwrap();
    offer_in(&mut tx, list, "b").await.unwrap();
    add_to_space_in(&mut tx, list, "b", None).await.unwrap();
    tx.commit().await.unwrap();
    add_file(&pool, "x.png").await;
    add_file(&pool, "b/y.png").await;
    insert_media_tag(&pool, "x.png", first, list).await;
    insert_media_tag(&pool, "b/y.png", second, list).await;
    let kind_ids: Vec<i64> = sqlx::query_scalar(crate::sq(
        "SELECT id FROM tag_kinds WHERE list_id = $1 ORDER BY id",
    ))
    .bind(list.0)
    .fetch_all(&pool)
    .await
    .unwrap();
    let group_ids: Vec<i64> = sqlx::query_scalar(crate::sq(
        "SELECT id FROM tag_groups WHERE list_id = $1 ORDER BY id",
    ))
    .bind(list.0)
    .fetch_all(&pool)
    .await
    .unwrap();
    let tag_ids: Vec<i64> = sqlx::query_scalar(crate::sq(
        "SELECT id FROM list_tags WHERE list_id = $1 ORDER BY id",
    ))
    .bind(list.0)
    .fetch_all(&pool)
    .await
    .unwrap();
    let mut tx = begin_write(&pool).await.unwrap();
    delete_list_in(&mut tx, list, OtherSpaces::Allow)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let rows: Vec<(&str, i64)> = vec![
        (
            "tag_lists",
            sqlx::query_scalar(crate::sq("SELECT COUNT(*) FROM tag_lists WHERE id = $1"))
                .bind(list.0)
                .fetch_one(&pool)
                .await
                .unwrap(),
        ),
        (
            "tag_list_offers",
            sqlx::query_scalar(crate::sq(
                "SELECT COUNT(*) FROM tag_list_offers WHERE list_id = $1",
            ))
            .bind(list.0)
            .fetch_one(&pool)
            .await
            .unwrap(),
        ),
        (
            "tag_list_attachments",
            sqlx::query_scalar(crate::sq(
                "SELECT COUNT(*) FROM tag_list_attachments WHERE list_id = $1",
            ))
            .bind(list.0)
            .fetch_one(&pool)
            .await
            .unwrap(),
        ),
        (
            "tag_kinds",
            sqlx::query_scalar(crate::sq(
                "SELECT COUNT(*) FROM tag_kinds WHERE list_id = $1",
            ))
            .bind(list.0)
            .fetch_one(&pool)
            .await
            .unwrap(),
        ),
        (
            "tag_groups",
            sqlx::query_scalar(crate::sq(
                "SELECT COUNT(*) FROM tag_groups WHERE list_id = $1",
            ))
            .bind(list.0)
            .fetch_one(&pool)
            .await
            .unwrap(),
        ),
        (
            "list_tags",
            sqlx::query_scalar(crate::sq(
                "SELECT COUNT(*) FROM list_tags WHERE list_id = $1",
            ))
            .bind(list.0)
            .fetch_one(&pool)
            .await
            .unwrap(),
        ),
        (
            "list_tag_aliases",
            sqlx::query_scalar(crate::sq(
                "SELECT COUNT(*) FROM list_tag_aliases WHERE list_id = $1",
            ))
            .bind(list.0)
            .fetch_one(&pool)
            .await
            .unwrap(),
        ),
        (
            "media_tags",
            sqlx::query_scalar(crate::sq(
                "SELECT COUNT(*) FROM media_tags WHERE list_id = $1",
            ))
            .bind(list.0)
            .fetch_one(&pool)
            .await
            .unwrap(),
        ),
    ];
    for (table, count) in rows {
        assert_eq!(count, 0, "{table}");
    }
    for kind_id in kind_ids {
        let count: i64 = sqlx::query_scalar(crate::sq(
            "SELECT COUNT(*) FROM tag_kind_names WHERE kind_id = $1",
        ))
        .bind(kind_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count, 0, "tag_kind_names {kind_id}");
    }
    for group_id in group_ids {
        let count: i64 = sqlx::query_scalar(crate::sq(
            "SELECT COUNT(*) FROM tag_group_names WHERE group_id = $1",
        ))
        .bind(group_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count, 0, "tag_group_names {group_id}");
    }
    for tag_id in tag_ids {
        let names: i64 = sqlx::query_scalar(crate::sq(
            "SELECT COUNT(*) FROM list_tag_names WHERE tag_id = $1",
        ))
        .bind(tag_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        let other_names: i64 = sqlx::query_scalar(crate::sq(
            "SELECT COUNT(*) FROM list_tag_other_names WHERE tag_id = $1",
        ))
        .bind(tag_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        let implications: i64 = sqlx::query_scalar(crate::sq(
            "SELECT COUNT(*) FROM list_tag_implications
             WHERE tag_id = $1 OR implies_tag_id = $1",
        ))
        .bind(tag_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(names, 0, "list_tag_names {tag_id}");
        assert_eq!(other_names, 0, "list_tag_other_names {tag_id}");
        assert_eq!(implications, 0, "list_tag_implications {tag_id}");
    }
    let media: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM media WHERE filename IN ('x.png', 'b/y.png')",
    ))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(media, 2);
}

#[tokio::test]
async fn add_waits_for_withdraw() {
    let pool = crate::test_support::pool().await;
    make_space(&pool, "b").await;
    let list = owned_list(&pool, Owner::Instance, "Shared").await;
    let mut setup = begin_write(&pool).await.unwrap();
    offer_in(&mut setup, list, "b").await.unwrap();
    setup.commit().await.unwrap();
    let mut first = begin_write(&pool).await.unwrap();
    withdraw_in(&mut first, list, "b").await.unwrap();
    let second_pool = pool.clone();
    let handle = tokio::spawn(async move {
        let mut second = begin_write(&second_pool).await.unwrap();
        let result = add_to_space_in(&mut second, list, "b", None).await;
        if result.is_ok() {
            second.commit().await.unwrap();
        }
        result
    });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(!handle.is_finished());
    first.commit().await.unwrap();
    assert!(matches!(handle.await.unwrap(), Err(EditError::NotOffered)));
    let attachment: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM tag_list_attachments WHERE list_id = $1 AND space = 'b'",
    ))
    .bind(list.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(attachment, 0);
}

#[tokio::test]
async fn space_delete_waits_for_add_to_space() {
    let pool = crate::test_support::pool().await;
    make_space(&pool, "a").await;
    make_space(&pool, "b").await;
    let list = owned_list(&pool, Owner::Space("a".into()), "Shared").await;
    let mut setup = begin_write(&pool).await.unwrap();
    offer_in(&mut setup, list, "b").await.unwrap();
    setup.commit().await.unwrap();
    let mut first = begin_write(&pool).await.unwrap();
    add_to_space_in(&mut first, list, "b", None).await.unwrap();
    let delete_pool = pool.clone();
    let handle = tokio::spawn(async move { crate::spaces::delete(&delete_pool, "a").await });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(!handle.is_finished());
    first.commit().await.unwrap();
    handle.await.unwrap().unwrap();
    let owner: Option<String> =
        sqlx::query_scalar(crate::sq("SELECT owner_space FROM tag_lists WHERE id = $1"))
            .bind(list.0)
            .fetch_one(&pool)
            .await
            .unwrap();
    let attachment: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM tag_list_attachments
         WHERE list_id = $1 AND space = 'b'",
    ))
    .bind(list.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((owner, attachment), (None, 1));
}

#[tokio::test]
async fn other_spaces_guard_refuses_delete_and_merge() {
    let pool = crate::test_support::pool().await;
    make_space(&pool, "a").await;
    make_space(&pool, "b").await;
    let list = owned_list(&pool, Owner::Space("a".into()), "Shared").await;
    let mut setup = begin_write(&pool).await.unwrap();
    let kind = create_kind_in(&mut setup, list, "Subject", Cardinality::Many, "en")
        .await
        .unwrap();
    let t1 = create_tag_in(&mut setup, list, kind, "First", "en")
        .await
        .unwrap();
    let t2 = create_tag_in(&mut setup, list, kind, "Second", "en")
        .await
        .unwrap();
    setup.commit().await.unwrap();
    let mut setup = begin_write(&pool).await.unwrap();
    offer_in(&mut setup, list, "b").await.unwrap();
    add_to_space_in(&mut setup, list, "b", None).await.unwrap();
    setup.commit().await.unwrap();

    let mut tx = begin_write(&pool).await.unwrap();
    assert!(matches!(
        delete_list_in(&mut tx, list, OtherSpaces::Refuse).await,
        Err(EditError::UsedByOtherSpaces { spaces: 1 })
    ));
    assert!(matches!(
        delete_tag_in(&mut tx, list, t1, OtherSpaces::Refuse).await,
        Err(EditError::UsedByOtherSpaces { spaces: 1 })
    ));
    assert!(matches!(
        merge_tag_in(&mut tx, list, t1, t2, OtherSpaces::Refuse, "en").await,
        Err(EditError::UsedByOtherSpaces { spaces: 1 })
    ));
    drop(tx);

    let mut tx = begin_write(&pool).await.unwrap();
    remove_from_space_in(&mut tx, list, "b").await.unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin_write(&pool).await.unwrap();
    delete_tag_in(&mut tx, list, t1, OtherSpaces::Refuse)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = begin_write(&pool).await.unwrap();
    add_to_space_in(&mut tx, list, "b", None).await.unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin_write(&pool).await.unwrap();
    delete_list_in(&mut tx, list, OtherSpaces::Allow)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn space_delete_hands_over_list_whose_tags_sit_outside_the_space() {
    let pool = crate::test_support::pool().await;
    make_space(&pool, "a").await;
    make_space(&pool, "b").await;
    let used = owned_list(&pool, Owner::Space("a".into()), "Used").await;
    let used_tag = tag(&pool, used, "X").await;
    let unused = owned_list(&pool, Owner::Space("a".into()), "Unused").await;
    let unused_tag = tag(&pool, unused, "Y").await;
    add_file(&pool, "a/own.png").await;
    add_file(&pool, "b/x.png").await;
    add_file(&pool, "y.png").await;
    insert_media_tag(&pool, "b/x.png", used_tag, used).await;
    insert_media_tag(&pool, "y.png", used_tag, used).await;
    insert_media_tag(&pool, "a/own.png", unused_tag, unused).await;

    crate::spaces::delete(&pool, "a").await.unwrap();

    let owner: Option<String> =
        sqlx::query_scalar(crate::sq("SELECT owner_space FROM tag_lists WHERE id = $1"))
            .bind(used.0)
            .fetch_one(&pool)
            .await
            .unwrap();
    let kept: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM media_tags WHERE list_id = $1",
    ))
    .bind(used.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    let unused_left: i64 =
        sqlx::query_scalar(crate::sq("SELECT COUNT(*) FROM tag_lists WHERE id = $1"))
            .bind(unused.0)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((owner, kept, unused_left), (None, 2, 0));
}

#[tokio::test]
async fn rating_named_under_english_on_a_german_site() {
    let pool = crate::test_support::pool().await;
    sqlx::query(crate::sq("DELETE FROM tag_lists WHERE builtin = 'rating'"))
        .execute(&pool)
        .await
        .unwrap();
    crate::settings::set(&pool, crate::settings::SITE_LOCALE, "de")
        .await
        .unwrap();
    crate::tag_lists::rating::ensure(&pool).await.unwrap();
    let locales: Vec<String> = sqlx::query_scalar(crate::sq(
        "SELECT DISTINCT n.locale FROM list_tag_names n
         JOIN list_tags t ON t.id = n.tag_id
         JOIN tag_lists l ON l.id = t.list_id
         WHERE l.builtin = 'rating'",
    ))
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(locales, vec!["en".to_owned()]);
    let options = crate::tag_lists::rating_options(&mut pool.acquire().await.unwrap(), "de")
        .await
        .unwrap();
    let names: Vec<&str> = options.iter().map(|option| option.name.as_str()).collect();
    assert_eq!(names, ["General", "Sensitive", "Questionable", "Explicit"]);
}
