use super::{add_file, make_space, new_list};
use crate::tag_lists::kinds::create_kind_in;
use crate::tag_lists::lists::{
    add_to_space_in, create_list_in, offer_in, remove_from_space_in, set_offered_to_all_in,
};
use crate::tag_lists::tags::{add_implication_in, create_tag_in, delete_tag_in};
use crate::tag_lists::{
    EditError, OtherSpaces, Owner, items_in_space, media_tags_for, other_spaces_using,
    set_media_tags_in,
};
use crate::{Pool, begin_write};
use ribotag::Cardinality;

async fn instance_list(pool: &Pool, name: &str) -> super::super::ListId {
    let mut tx = begin_write(pool).await.unwrap();
    let list = create_list_in(&mut tx, &Owner::Instance, name, "en")
        .await
        .unwrap();
    set_offered_to_all_in(&mut tx, list, true).await.unwrap();
    tx.commit().await.unwrap();
    list
}

async fn space_list(pool: &Pool, space: &str, name: &str) -> super::super::ListId {
    let mut tx = begin_write(pool).await.unwrap();
    let list = create_list_in(&mut tx, &Owner::Space(space.into()), name, "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    list
}

async fn tags(
    pool: &Pool,
    list: super::super::ListId,
    kind_name: &str,
    cardinality: Cardinality,
    names: &[&str],
) -> (ribotag::KindId, Vec<ribotag::TagId>) {
    let mut tx = begin_write(pool).await.unwrap();
    let kind = create_kind_in(&mut tx, list, kind_name, cardinality, "en")
        .await
        .unwrap();
    let mut ids = Vec::new();
    for name in names {
        ids.push(
            create_tag_in(&mut tx, list, kind, name, "en")
                .await
                .unwrap(),
        );
    }
    tx.commit().await.unwrap();
    (kind, ids)
}

async fn media(pool: &Pool, filename: &str, tags: &[ribotag::TagId]) {
    add_file(pool, filename).await;
    let mut tx = begin_write(pool).await.unwrap();
    set_media_tags_in(&mut tx, filename, tags, &[], None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn remove_and_add_back_restores_tags() {
    let pool = crate::test_support::pool().await;
    make_space(&pool, "c").await;
    let list = instance_list(&pool, "Shared").await;
    let (_, tags) = tags(&pool, list, "Subject", Cardinality::Many, &["Cat"]).await;
    let tag = tags[0];
    let mut tx = begin_write(&pool).await.unwrap();
    add_to_space_in(&mut tx, list, "c", None).await.unwrap();
    tx.commit().await.unwrap();
    media(&pool, "c/x.png", &[tag]).await;
    let shown = media_tags_for(&mut pool.acquire().await.unwrap(), "c/x.png", "en")
        .await
        .unwrap();
    assert_eq!(shown.len(), 1);
    let mut tx = begin_write(&pool).await.unwrap();
    remove_from_space_in(&mut tx, list, "c").await.unwrap();
    tx.commit().await.unwrap();
    assert!(
        media_tags_for(&mut pool.acquire().await.unwrap(), "c/x.png", "en")
            .await
            .unwrap()
            .is_empty()
    );
    let stored: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM media_tags WHERE filename = 'c/x.png'",
    ))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stored, 1);
    let mut tx = begin_write(&pool).await.unwrap();
    add_to_space_in(&mut tx, list, "c", None).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        media_tags_for(&mut pool.acquire().await.unwrap(), "c/x.png", "en")
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn same_kind_key_in_two_lists_stays_apart() {
    let pool = crate::test_support::pool().await;
    make_space(&pool, "s").await;
    let first = new_list(&pool, "Subjects").await;
    let second = new_list(&pool, "Places").await;
    let (_, first_tags) = tags(&pool, first, "Place", Cardinality::Many, &["Person"]).await;
    let (_, second_tags) = tags(&pool, second, "Place", Cardinality::Many, &["City"]).await;
    let mut tx = begin_write(&pool).await.unwrap();
    offer_in(&mut tx, first, "s").await.unwrap();
    offer_in(&mut tx, second, "s").await.unwrap();
    add_to_space_in(&mut tx, first, "s", None).await.unwrap();
    add_to_space_in(&mut tx, second, "s", None).await.unwrap();
    tx.commit().await.unwrap();
    media(&pool, "s/x.png", &[first_tags[0]]).await;
    let mut tx = begin_write(&pool).await.unwrap();
    set_media_tags_in(&mut tx, "s/x.png", &[second_tags[0]], &[], None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let shown = media_tags_for(&mut pool.acquire().await.unwrap(), "s/x.png", "en")
        .await
        .unwrap();
    assert_eq!(shown.len(), 2);
    let lists: std::collections::HashSet<_> = shown.iter().map(|tag| tag.list).collect();
    assert_eq!(lists, [first, second].into_iter().collect());
    let mut tx = begin_write(&pool).await.unwrap();
    delete_tag_in(&mut tx, first, first_tags[0], OtherSpaces::Allow)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let shown = media_tags_for(&mut pool.acquire().await.unwrap(), "s/x.png", "en")
        .await
        .unwrap();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].list, second);
}

#[tokio::test]
async fn implied_tags_are_added() {
    let pool = crate::test_support::pool().await;
    let list = instance_list(&pool, "Implications").await;
    let (_, tags) = tags(
        &pool,
        list,
        "Animal",
        Cardinality::Many,
        &["Animal", "Bird", "Crow"],
    )
    .await;
    let (animal, bird, crow) = (tags[0], tags[1], tags[2]);
    let mut tx = begin_write(&pool).await.unwrap();
    add_implication_in(&mut tx, list, crow, bird, "en")
        .await
        .unwrap();
    add_implication_in(&mut tx, list, bird, animal, "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    media(&pool, "x.png", &[crow]).await;
    let shown = media_tags_for(&mut pool.acquire().await.unwrap(), "x.png", "en")
        .await
        .unwrap();
    assert_eq!(
        shown.iter().map(|tag| tag.tag).collect::<Vec<_>>(),
        vec![animal, bird, crow]
    );
    let mut tx = begin_write(&pool).await.unwrap();
    set_media_tags_in(&mut tx, "x.png", &[], &[bird], None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let shown = media_tags_for(&mut pool.acquire().await.unwrap(), "x.png", "en")
        .await
        .unwrap();
    assert_eq!(
        shown.iter().map(|tag| tag.tag).collect::<Vec<_>>(),
        vec![animal, crow]
    );
}

#[tokio::test]
async fn rating_replaces_rating() {
    let pool = crate::test_support::pool().await;
    let list = crate::tag_lists::rating_list(&mut pool.acquire().await.unwrap())
        .await
        .unwrap();
    let general: i64 = sqlx::query_scalar(crate::sq(
        "SELECT id FROM list_tags WHERE list_id = $1 AND canonical = 'general'",
    ))
    .bind(list.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    let explicit: i64 = sqlx::query_scalar(crate::sq(
        "SELECT id FROM list_tags WHERE list_id = $1 AND canonical = 'explicit'",
    ))
    .bind(list.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    let general = ribotag::TagId(general);
    let explicit = ribotag::TagId(explicit);
    media(&pool, "x.png", &[general]).await;
    let mut tx = begin_write(&pool).await.unwrap();
    set_media_tags_in(&mut tx, "x.png", &[explicit], &[], None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let shown = media_tags_for(&mut pool.acquire().await.unwrap(), "x.png", "en")
        .await
        .unwrap();
    assert_eq!(
        shown.iter().map(|tag| tag.tag.0).collect::<Vec<_>>(),
        vec![explicit.0]
    );
}

#[tokio::test]
async fn two_tags_of_a_one_kind_are_refused() {
    let pool = crate::test_support::pool().await;
    let list = crate::tag_lists::rating_list(&mut pool.acquire().await.unwrap())
        .await
        .unwrap();
    let sensitive: i64 = sqlx::query_scalar(crate::sq(
        "SELECT id FROM list_tags WHERE list_id = $1 AND canonical = 'sensitive'",
    ))
    .bind(list.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    let general: i64 = sqlx::query_scalar(crate::sq(
        "SELECT id FROM list_tags WHERE list_id = $1 AND canonical = 'general'",
    ))
    .bind(list.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    let explicit: i64 = sqlx::query_scalar(crate::sq(
        "SELECT id FROM list_tags WHERE list_id = $1 AND canonical = 'explicit'",
    ))
    .bind(list.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    add_file(&pool, "x.png").await;
    let mut tx = begin_write(&pool).await.unwrap();
    set_media_tags_in(&mut tx, "x.png", &[ribotag::TagId(sensitive)], &[], None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin_write(&pool).await.unwrap();
    assert!(matches!(
        set_media_tags_in(
            &mut tx,
            "x.png",
            &[ribotag::TagId(general), ribotag::TagId(explicit)],
            &[],
            None,
        )
        .await,
        Err(EditError::OneTagPerKind { .. })
    ));
    drop(tx);
    let tags: Vec<i64> = sqlx::query_scalar(crate::sq(
        "SELECT tag_id FROM media_tags WHERE filename = 'x.png' ORDER BY tag_id",
    ))
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(tags, vec![sensitive]);
}

#[tokio::test]
async fn tag_from_unused_list_is_refused() {
    let pool = crate::test_support::pool().await;
    make_space(&pool, "b").await;
    make_space(&pool, "c").await;
    let list = space_list(&pool, "b", "B only").await;
    let (_, tags) = tags(&pool, list, "Subject", Cardinality::Many, &["Tag"]).await;
    add_file(&pool, "c/x.png").await;
    let mut tx = begin_write(&pool).await.unwrap();
    assert!(matches!(
        set_media_tags_in(&mut tx, "c/x.png", &tags, &[], None).await,
        Err(EditError::ListNotUsed { list: id }) if id == list.0
    ));
    assert!(matches!(
        set_media_tags_in(&mut tx, "c/x.png", &[], &tags, None).await,
        Err(EditError::ListNotUsed { list: id }) if id == list.0
    ));
    drop(tx);
}

#[tokio::test]
async fn root_files_use_instance_lists() {
    let pool = crate::test_support::pool().await;
    make_space(&pool, "s").await;
    let instance = instance_list(&pool, "Instance").await;
    let space = space_list(&pool, "s", "Space").await;
    let (_, instance_tags) = tags(&pool, instance, "Subject", Cardinality::Many, &["Root"]).await;
    let (_, space_tags) = tags(&pool, space, "Subject", Cardinality::Many, &["Space"]).await;
    media(&pool, "y.png", &instance_tags).await;
    add_file(&pool, "s/x.png").await;
    let mut tx = begin_write(&pool).await.unwrap();
    assert!(matches!(
        set_media_tags_in(&mut tx, "y.png", &space_tags, &[], None).await,
        Err(EditError::ListNotUsed { list: id }) if id == space.0
    ));
    tx.commit().await.unwrap();
    let rating = crate::tag_lists::rating_list(&mut pool.acquire().await.unwrap())
        .await
        .unwrap();
    let general: i64 = sqlx::query_scalar(crate::sq(
        "SELECT id FROM list_tags WHERE list_id = $1 AND canonical = 'general'",
    ))
    .bind(rating.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    let explicit: i64 = sqlx::query_scalar(crate::sq(
        "SELECT id FROM list_tags WHERE list_id = $1 AND canonical = 'explicit'",
    ))
    .bind(rating.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    let mut tx = begin_write(&pool).await.unwrap();
    set_media_tags_in(&mut tx, "y.png", &[ribotag::TagId(general)], &[], None)
        .await
        .unwrap();
    set_media_tags_in(&mut tx, "s/x.png", &[ribotag::TagId(explicit)], &[], None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(
        media_tags_for(&mut pool.acquire().await.unwrap(), "y.png", "en")
            .await
            .unwrap()
            .iter()
            .any(|tag| tag.tag.0 == general)
    );
    assert!(
        media_tags_for(&mut pool.acquire().await.unwrap(), "s/x.png", "en")
            .await
            .unwrap()
            .iter()
            .any(|tag| tag.tag.0 == explicit)
    );
}

#[tokio::test]
async fn unknown_file_is_refused() {
    let pool = crate::test_support::pool().await;
    let mut tx = begin_write(&pool).await.unwrap();
    assert!(matches!(
        set_media_tags_in(&mut tx, "missing.png", &[], &[], None).await,
        Err(EditError::UnknownMedia)
    ));
    drop(tx);
}

#[tokio::test]
async fn names_fall_back_to_canonical() {
    let pool = crate::test_support::pool().await;
    let list = new_list(&pool, "Names").await;
    let mut tx = begin_write(&pool).await.unwrap();
    let kind = create_kind_in(&mut tx, list, "Subject", Cardinality::Many, "en")
        .await
        .unwrap();
    let tag = create_tag_in(&mut tx, list, kind, "Deutscher Name", "de")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let tags = vec![tag];
    media(&pool, "x.png", &tags).await;
    let shown = media_tags_for(&mut pool.acquire().await.unwrap(), "x.png", "en")
        .await
        .unwrap();
    assert_eq!(shown[0].name, "deutscher_name");
}

#[tokio::test]
async fn media_tags_for_normalises_locale() {
    let pool = crate::test_support::pool().await;
    let list = crate::tag_lists::rating_list(&mut pool.acquire().await.unwrap())
        .await
        .unwrap();
    let general: i64 = sqlx::query_scalar(crate::sq(
        "SELECT id FROM list_tags WHERE list_id = $1 AND canonical = 'general'",
    ))
    .bind(list.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    media(&pool, "x.png", &[ribotag::TagId(general)]).await;
    let shown = media_tags_for(&mut pool.acquire().await.unwrap(), "x.png", "EN")
        .await
        .unwrap();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].name, "General");
}

/// Adding a tag list to a space locks the space, then the list. A move of a
/// file with a tag of that list also renames the cover of the space.
#[cfg(feature = "postgres")]
#[tokio::test]
async fn a_move_waits_for_a_space_before_it_holds_a_tag_list() {
    use crate::media::rename;
    let pool = crate::test_support::pool().await;
    let list = instance_list(&pool, "Subjects").await;
    let (_, tags) = tags(&pool, list, "Subject", Cardinality::Many, &["One"]).await;
    media(&pool, "x.png", &tags).await;
    make_space(&pool, "shop").await;
    sqlx::query("UPDATE spaces SET cover = 'x.png'")
        .execute(&pool)
        .await
        .unwrap();

    let mut adding = begin_write(&pool).await.unwrap();
    let holder: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut **adding)
        .await
        .unwrap();
    crate::grant_authority::lock_space(&mut adding, "shop")
        .await
        .unwrap();
    let moving = tokio::spawn({
        let pool = pool.clone();
        async move {
            let old = crate::media::find(&pool, "x.png").await.unwrap().unwrap();
            let new = crate::media::MediaRow {
                filename: "y.png".into(),
                ..old
            };
            let mut tx = rename::begin(&pool).await.unwrap();
            rename::record(
                &mut tx,
                None,
                &[("x.png", "y.png")],
                &[("x.png".into(), new)],
            )
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }
    });
    crate::test_support::wait_until_blocked_by(&pool, holder).await;
    add_to_space_in(&mut adding, list, "shop", None)
        .await
        .unwrap();
    adding.commit().await.unwrap();
    tokio::time::timeout(crate::test_support::HANG_LIMIT, moving)
        .await
        .expect("the move must end")
        .unwrap();
    let cover: String = sqlx::query_scalar("SELECT cover FROM spaces")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(cover, "y.png");
}

/// A space that adds a list holds itself while it waits for the list.
#[cfg(feature = "postgres")]
#[tokio::test]
async fn an_offer_waits_for_the_space_before_it_holds_the_list() {
    let pool = crate::test_support::pool().await;
    let list = instance_list(&pool, "Subjects").await;
    make_space(&pool, "shop").await;

    let mut adding = begin_write(&pool).await.unwrap();
    let holder: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut **adding)
        .await
        .unwrap();
    crate::grant_authority::lock_space(&mut adding, "shop")
        .await
        .unwrap();
    let offering = tokio::spawn({
        let pool = pool.clone();
        async move {
            let mut tx = begin_write(&pool).await.unwrap();
            offer_in(&mut tx, list, "shop").await.unwrap();
            tx.commit().await.unwrap();
        }
    });
    crate::test_support::wait_until_blocked_by(&pool, holder).await;
    add_to_space_in(&mut adding, list, "shop", None)
        .await
        .unwrap();
    adding.commit().await.unwrap();
    tokio::time::timeout(crate::test_support::HANG_LIMIT, offering)
        .await
        .expect("the offer must end")
        .unwrap();
    let mut conn = pool.acquire().await.unwrap();
    assert_eq!(
        crate::tag_lists::offers(&mut conn, list).await.unwrap(),
        ["shop"]
    );
}

#[tokio::test]
async fn rename_row_carries_media_tags() {
    let pool = crate::test_support::pool().await;
    make_space(&pool, "a").await;
    let list = instance_list(&pool, "Rename").await;
    let (_, tags) = tags(&pool, list, "Subject", Cardinality::Many, &["One", "Two"]).await;
    let mut attach = begin_write(&pool).await.unwrap();
    add_to_space_in(&mut attach, list, "a", None).await.unwrap();
    attach.commit().await.unwrap();
    media(&pool, "a/x.png", &tags).await;
    let mut conn = pool.acquire().await.unwrap();
    assert_eq!(items_in_space(&mut conn, list, "a").await.unwrap(), 1);
    assert_eq!(other_spaces_using(&mut conn, list).await.unwrap(), 1);
    drop(conn);
    let new_row = crate::media::MediaRow {
        filename: "b/x.png".into(),
        content_type: "image/png".into(),
        size: 8,
        sha256: "sha256-b/x.png".into(),
        uploaded_at: 1,
        uploaded_by: None,
        backend: "local".into(),
        is_private: false,
        probe_json: None,
    };
    let mut tx = pool.begin().await.unwrap();
    crate::media::rename::rename_row(&mut tx, "a/x.png", &new_row)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let old: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM media_tags WHERE filename = 'a/x.png'",
    ))
    .fetch_one(&pool)
    .await
    .unwrap();
    let new: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM media_tags WHERE filename = 'b/x.png'",
    ))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((old, new), (0, 2));
    // The tags' space follows the file: counts per space now find it in b.
    let mut conn = pool.acquire().await.unwrap();
    assert_eq!(items_in_space(&mut conn, list, "a").await.unwrap(), 0);
    assert_eq!(items_in_space(&mut conn, list, "b").await.unwrap(), 1);
    assert_eq!(other_spaces_using(&mut conn, list).await.unwrap(), 2);
    drop(conn);

    media(&pool, "d.png", &[tags[0]]).await;
    media(&pool, "c.png", &[tags[1]]).await;
    let destination = crate::media::MediaRow {
        filename: "d.png".into(),
        content_type: "image/png".into(),
        size: 8,
        sha256: "sha256-d.png-renamed".into(),
        uploaded_at: 1,
        uploaded_by: None,
        backend: "local".into(),
        is_private: false,
        probe_json: None,
    };
    let mut tx = pool.begin().await.unwrap();
    crate::media::rename::rename_row(&mut tx, "c.png", &destination)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let destination_tags: Vec<i64> = sqlx::query_scalar(crate::sq(
        "SELECT tag_id FROM media_tags WHERE filename = 'd.png' ORDER BY tag_id",
    ))
    .fetch_all(&pool)
    .await
    .unwrap();
    let old_destination_tags: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM media_tags WHERE filename = 'c.png'",
    ))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(destination_tags, vec![tags[1].0]);
    assert_eq!(old_destination_tags, 0);
}

#[tokio::test]
async fn concurrent_ratings_leave_one() {
    let pool = crate::test_support::pool().await;
    let list = crate::tag_lists::rating_list(&mut pool.acquire().await.unwrap())
        .await
        .unwrap();
    let ids: Vec<i64> = sqlx::query_scalar(crate::sq(
        "SELECT id FROM list_tags WHERE list_id = $1 ORDER BY id",
    ))
    .bind(list.0)
    .fetch_all(&pool)
    .await
    .unwrap();
    add_file(&pool, "x.png").await;
    let mut first = begin_write(&pool).await.unwrap();
    set_media_tags_in(&mut first, "x.png", &[ribotag::TagId(ids[0])], &[], None)
        .await
        .unwrap();
    let explicit = ids[3];
    let second_pool = pool.clone();
    let handle = tokio::spawn(async move {
        let mut second = begin_write(&second_pool).await.unwrap();
        let result =
            set_media_tags_in(&mut second, "x.png", &[ribotag::TagId(explicit)], &[], None).await;
        if result.is_ok() {
            second.commit().await.unwrap();
        }
        result
    });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(!handle.is_finished());
    first.commit().await.unwrap();
    handle.await.unwrap().unwrap();
    let tags: Vec<i64> = sqlx::query_scalar(crate::sq(
        "SELECT tag_id FROM media_tags WHERE filename = 'x.png'",
    ))
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(tags, vec![explicit]);
}

#[tokio::test]
async fn names_fall_back_to_english() {
    let pool = crate::test_support::pool().await;
    let list = instance_list(&pool, "Animals").await;
    let mut tx = begin_write(&pool).await.unwrap();
    let kind = create_kind_in(&mut tx, list, "Subject", Cardinality::Many, "en")
        .await
        .unwrap();
    let english = create_tag_in(&mut tx, list, kind, "Cat", "en")
        .await
        .unwrap();
    let french = create_tag_in(&mut tx, list, kind, "Chien", "fr")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    add_file(&pool, "x.png").await;
    let mut tx = begin_write(&pool).await.unwrap();
    set_media_tags_in(&mut tx, "x.png", &[english, french], &[], None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let canonical = |id: i64| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, String>(crate::sq(
                "SELECT canonical FROM list_tags WHERE id = $1",
            ))
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    assert_ne!(canonical(english.0).await, "Cat");
    let french_canonical = canonical(french.0).await;

    let shown = media_tags_for(&mut pool.acquire().await.unwrap(), "x.png", "de")
        .await
        .unwrap();
    let mut names: Vec<String> = shown.into_iter().map(|tag| tag.name).collect();
    names.sort();
    let mut expected = vec!["Cat".to_owned(), french_canonical];
    expected.sort();
    assert_eq!(names, expected);
}

#[tokio::test]
async fn stored_space_follows_the_media_scope_rule() {
    let pool = crate::test_support::pool().await;
    let list = instance_list(&pool, "Spaces").await;
    let (_, tags) = tags(&pool, list, "Subject", Cardinality::Many, &["One"]).await;
    let names = [
        "root.png",
        "a/x.png",
        "a-b_c9/x.png",
        "Caps/x.png",
        "-a/x.png",
        "_meta/x.png",
        "_meta/sub/x.png",
        "a/b/x.png",
        "a/.hidden",
        "a/",
        "/x.png",
        "a.b/x.png",
        "a b/x.png",
        "a\\b/x.png",
        "a/x\\y.png",
        "\u{e9}/x.png",
        "a]/x.png",
        "a*/x.png",
        "a//x.png",
        "a/-x.png",
    ];
    for name in names {
        add_file(&pool, name).await;
        sqlx::query(crate::sq(
            "INSERT INTO media_tags (filename, tag_id, list_id, added_at) VALUES ($1, $2, $3, 1)",
        ))
        .bind(name)
        .bind(tags[0].0)
        .bind(list.0)
        .execute(&pool)
        .await
        .unwrap();
    }
    let stored: Vec<(String, Option<String>)> =
        sqlx::query_as(crate::sq("SELECT filename, space FROM media_tags"))
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(stored.len(), names.len());
    for (filename, space) in &stored {
        assert_eq!(
            space.as_deref(),
            sakka_content::media_scope::scoped_prefix(filename),
            "{filename}"
        );
    }
    let space_of = |name: &str| {
        stored
            .iter()
            .find(|(filename, _)| filename == name)
            .and_then(|(_, space)| space.clone())
    };
    assert_eq!(space_of("a/x.png").as_deref(), Some("a"));
    assert_eq!(space_of("root.png"), None);
    assert_eq!(space_of("a/b/x.png"), None);
    assert_eq!(space_of("_meta/x.png"), None);
}
