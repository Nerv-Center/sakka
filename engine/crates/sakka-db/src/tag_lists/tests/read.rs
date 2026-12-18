use super::{add_file, make_space};
use crate::tag_lists::kinds::create_kind_in;
use crate::tag_lists::lists::{add_to_space_in, create_list_in, offer_in, set_offered_to_all_in};
use crate::tag_lists::read::{
    TagQuery, attachments, find_list, items_in_space, kind_in_list, kinds, offered_lists, offers,
    search_tags, tag_count, tag_options, tags_in_list,
};
use crate::tag_lists::tags::{add_alias_in, add_implication_in, create_tag_in};
use crate::tag_lists::{ListId, Owner, RATING, rating_options};
use crate::{Pool, begin_write};
use ribotag::Cardinality;

async fn make_list(pool: &Pool, owner: Owner, name: &str) -> ListId {
    let mut tx = begin_write(pool).await.unwrap();
    let list = create_list_in(&mut tx, &owner, name, "en").await.unwrap();
    tx.commit().await.unwrap();
    list
}

async fn make_kind(pool: &Pool, list: ListId, name: &str, locale: &str) -> ribotag::KindId {
    let mut tx = begin_write(pool).await.unwrap();
    let kind = create_kind_in(&mut tx, list, name, Cardinality::Many, locale)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    kind
}

async fn make_tag(
    pool: &Pool,
    list: ListId,
    kind: ribotag::KindId,
    name: &str,
    locale: &str,
) -> ribotag::TagId {
    let mut tx = begin_write(pool).await.unwrap();
    let tag = create_tag_in(&mut tx, list, kind, name, locale)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    tag
}

async fn insert_media_tag(pool: &Pool, filename: &str, tag: ribotag::TagId, list: ListId) {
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

async fn add_alias(pool: &Pool, list: ListId, tag: ribotag::TagId, alias: &str) {
    let mut tx = begin_write(pool).await.unwrap();
    add_alias_in(&mut tx, list, tag, alias, "en").await.unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn find_list_reads_owner_and_offer_to_all() {
    let pool = crate::test_support::pool().await;
    make_space(&pool, "space").await;

    let instance = {
        let mut tx = begin_write(&pool).await.unwrap();
        let list = create_list_in(&mut tx, &Owner::Instance, "Instance", "en")
            .await
            .unwrap();
        set_offered_to_all_in(&mut tx, list, true).await.unwrap();
        tx.commit().await.unwrap();
        list
    };
    let owned = make_list(&pool, Owner::Space("space".into()), "Owned").await;
    let mut conn = pool.acquire().await.unwrap();
    let instance_row = find_list(&mut conn, instance).await.unwrap().unwrap();
    let owned_row = find_list(&mut conn, owned).await.unwrap().unwrap();
    assert_eq!(instance_row.owner, Owner::Instance);
    assert!(instance_row.offered_to_all);
    assert_eq!(owned_row.owner, Owner::Space("space".into()));
    assert!(!owned_row.offered_to_all);
    assert!(
        find_list(&mut conn, ListId(i64::MAX))
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn offered_lists_leave_out_owned_added_and_rating() {
    let pool = crate::test_support::pool().await;
    for space in ["a", "b"] {
        make_space(&pool, space).await;
    }
    let l1 = {
        let mut tx = begin_write(&pool).await.unwrap();
        let list = create_list_in(&mut tx, &Owner::Space("a".into()), "L1", "en")
            .await
            .unwrap();
        offer_in(&mut tx, list, "b").await.unwrap();
        tx.commit().await.unwrap();
        list
    };
    let l2 = {
        let mut tx = begin_write(&pool).await.unwrap();
        let list = create_list_in(&mut tx, &Owner::Instance, "L2", "en")
            .await
            .unwrap();
        set_offered_to_all_in(&mut tx, list, true).await.unwrap();
        tx.commit().await.unwrap();
        list
    };
    let l3 = {
        let mut tx = begin_write(&pool).await.unwrap();
        let list = create_list_in(&mut tx, &Owner::Instance, "L3", "en")
            .await
            .unwrap();
        offer_in(&mut tx, list, "b").await.unwrap();
        add_to_space_in(&mut tx, list, "b", None).await.unwrap();
        tx.commit().await.unwrap();
        list
    };

    let mut conn = pool.acquire().await.unwrap();
    let b = offered_lists(&mut conn, "b").await.unwrap();
    assert_eq!(
        b.iter().map(|list| list.id).collect::<Vec<_>>(),
        vec![l1, l2]
    );
    let a = offered_lists(&mut conn, "a").await.unwrap();
    assert_eq!(a.iter().map(|list| list.id).collect::<Vec<_>>(), vec![l2]);
    assert!(!b.iter().any(|list| list.builtin.as_deref() == Some(RATING)));
    assert!(!b.iter().any(|list| list.id == l3));
}

#[tokio::test]
async fn offers_and_attachments_list_every_space() {
    let pool = crate::test_support::pool().await;
    make_space(&pool, "a").await;
    make_space(&pool, "b").await;
    sqlx::query(crate::sq(
        "INSERT INTO spaces (slug, name, visibility) VALUES ($1, $1, 'private')",
    ))
    .bind("private")
    .execute(&pool)
    .await
    .unwrap();
    let list = make_list(&pool, Owner::Instance, "Offered").await;
    let mut tx = begin_write(&pool).await.unwrap();
    for space in ["private", "a"] {
        offer_in(&mut tx, list, space).await.unwrap();
    }
    add_to_space_in(&mut tx, list, "private", None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut conn = pool.acquire().await.unwrap();
    assert_eq!(
        offers(&mut conn, list).await.unwrap(),
        vec!["a".to_owned(), "private".to_owned()]
    );
    assert_eq!(
        attachments(&mut conn, list).await.unwrap(),
        vec!["private".to_owned()]
    );
}

#[tokio::test]
async fn items_in_space_counts_only_that_space() {
    let pool = crate::test_support::pool().await;
    for space in ["a", "b"] {
        make_space(&pool, space).await;
    }
    let list = make_list(&pool, Owner::Instance, "Items").await;
    let kind = make_kind(&pool, list, "Subject", "en").await;
    let tag = make_tag(&pool, list, kind, "Example", "en").await;
    for filename in ["a/x.png", "a/y.png", "b/z.png", "r.png"] {
        add_file(&pool, filename).await;
        insert_media_tag(&pool, filename, tag, list).await;
    }
    let mut conn = pool.acquire().await.unwrap();
    assert_eq!(items_in_space(&mut conn, list, "a").await.unwrap(), 2);
    assert_eq!(items_in_space(&mut conn, list, "b").await.unwrap(), 1);
}

#[tokio::test]
async fn kinds_have_names_counts_and_order() {
    let pool = crate::test_support::pool().await;
    let list = make_list(&pool, Owner::Instance, "Kinds").await;
    let named = make_kind(&pool, list, "Named", "en").await;
    let fallback = make_kind(&pool, list, "Fallback", "de").await;
    make_tag(&pool, list, named, "One", "en").await;
    make_tag(&pool, list, fallback, "Two", "en").await;
    make_tag(&pool, list, fallback, "Three", "en").await;
    let mut conn = pool.acquire().await.unwrap();
    let result = kinds(&mut conn, list, "EN").await.unwrap();
    assert_eq!(result.len(), 3);
    assert_eq!(
        result
            .iter()
            .map(|kind| kind.name.as_str())
            .collect::<Vec<_>>(),
        vec!["General", "Named", "fallback"]
    );
    assert_eq!(result[0].tags, 0);
    assert_eq!(result[1].tags, 1);
    assert_eq!(result[2].tags, 2);
    assert_eq!(tag_count(&mut conn, list).await.unwrap(), 3);
    assert_eq!(result[1].id, named);
}

#[tokio::test]
async fn search_tags_matches_name_canonical_and_alias() {
    let pool = crate::test_support::pool().await;
    let list = make_list(&pool, Owner::Instance, "Search").await;
    let kind = make_kind(&pool, list, "Subject", "en").await;
    let long = make_tag(&pool, list, kind, "long hair", "en").await;
    make_tag(&pool, list, kind, "short hair", "en").await;
    make_tag(&pool, list, kind, "cat", "en").await;
    add_alias(&pool, list, long, "very long hair").await;
    let mut conn = pool.acquire().await.unwrap();
    let long_result = search_tags(
        &mut conn,
        list,
        "EN",
        TagQuery {
            q: "LONG",
            kind: None,
            offset: 0,
            limit: 20,
        },
    )
    .await
    .unwrap();
    assert_eq!(long_result.tags.len(), 1);
    assert_eq!(long_result.tags[0].name, "long hair");
    let alias_result = search_tags(
        &mut conn,
        list,
        "en",
        TagQuery {
            q: "very",
            kind: None,
            offset: 0,
            limit: 20,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        alias_result
            .tags
            .iter()
            .map(|tag| tag.id)
            .collect::<Vec<_>>(),
        vec![long]
    );
    let all = search_tags(
        &mut conn,
        list,
        "en",
        TagQuery {
            q: "",
            kind: None,
            offset: 0,
            limit: 20,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        all.tags
            .iter()
            .map(|tag| tag.name.as_str())
            .collect::<Vec<_>>(),
        vec!["cat", "long hair", "short hair"]
    );
}

#[tokio::test]
async fn search_tags_pages_and_filters_by_kind() {
    let pool = crate::test_support::pool().await;
    let list = make_list(&pool, Owner::Instance, "Pages").await;
    let first = make_kind(&pool, list, "First", "en").await;
    let second = make_kind(&pool, list, "Second", "en").await;
    for (kind, name) in [
        (first, "alpha"),
        (first, "charlie"),
        (first, "echo"),
        (second, "bravo"),
        (second, "delta"),
    ] {
        make_tag(&pool, list, kind, name, "en").await;
    }
    let mut conn = pool.acquire().await.unwrap();
    let page = search_tags(
        &mut conn,
        list,
        "en",
        TagQuery {
            q: "",
            kind: None,
            offset: 2,
            limit: 2,
        },
    )
    .await
    .unwrap();
    assert_eq!(page.total, 5);
    assert_eq!(
        page.tags
            .iter()
            .map(|tag| tag.name.as_str())
            .collect::<Vec<_>>(),
        vec!["charlie", "delta"]
    );
    let filtered = search_tags(
        &mut conn,
        list,
        "en",
        TagQuery {
            q: "",
            kind: Some(second),
            offset: 0,
            limit: 20,
        },
    )
    .await
    .unwrap();
    assert_eq!(filtered.total, 2);
    assert_eq!(filtered.tags.len(), 2);
    assert!(filtered.tags.iter().all(|tag| tag.kind == second));
}

#[tokio::test]
async fn search_tags_reads_aliases_implications_and_counts() {
    let pool = crate::test_support::pool().await;
    let list = make_list(&pool, Owner::Instance, "Details").await;
    let kind = make_kind(&pool, list, "Subject", "en").await;
    let source = make_tag(&pool, list, kind, "Source", "en").await;
    let target = make_tag(&pool, list, kind, "Target", "en").await;
    add_alias(&pool, list, source, "First").await;
    add_alias(&pool, list, source, "Primary").await;
    let mut tx = begin_write(&pool).await.unwrap();
    add_implication_in(&mut tx, list, source, target, "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for filename in ["one.png", "two.png", "three.png"] {
        add_file(&pool, filename).await;
        insert_media_tag(&pool, filename, source, list).await;
    }
    let mut conn = pool.acquire().await.unwrap();
    let result = search_tags(
        &mut conn,
        list,
        "en",
        TagQuery {
            q: "source",
            kind: None,
            offset: 0,
            limit: 20,
        },
    )
    .await
    .unwrap();
    let tag = &result.tags[0];
    assert_eq!(tag.aliases, vec!["First".to_owned(), "Primary".to_owned()]);
    assert_eq!(
        tag.implies,
        vec![crate::tag_lists::ImpliedTag {
            id: target,
            kind,
            name: "Target".to_owned(),
        }]
    );
    assert_eq!(tag.media_items, 3);
}

#[tokio::test]
async fn search_escapes_like_characters() {
    let pool = crate::test_support::pool().await;
    let list = make_list(&pool, Owner::Instance, "Escapes").await;
    let kind = make_kind(&pool, list, "Subject", "en").await;
    make_tag(&pool, list, kind, "50%", "en").await;
    make_tag(&pool, list, kind, "500", "en").await;
    make_tag(&pool, list, kind, "a_b", "en").await;
    make_tag(&pool, list, kind, "axb", "en").await;
    make_tag(&pool, list, kind, "c!d", "en").await;
    make_tag(&pool, list, kind, "cd", "en").await;
    let mut conn = pool.acquire().await.unwrap();
    let result = search_tags(
        &mut conn,
        list,
        "en",
        TagQuery {
            q: "50%",
            kind: None,
            offset: 0,
            limit: 20,
        },
    )
    .await
    .unwrap();
    assert_eq!(result.tags.len(), 1);
    assert_eq!(result.tags[0].name, "50%");
    for (q, expected) in [("a_b", "a_b"), ("c!d", "c!d")] {
        let result = search_tags(
            &mut conn,
            list,
            "en",
            TagQuery {
                q,
                kind: None,
                offset: 0,
                limit: 20,
            },
        )
        .await
        .unwrap();
        let names: Vec<&str> = result.tags.iter().map(|tag| tag.name.as_str()).collect();
        assert_eq!(names, [expected], "query {q}");
    }
}

#[tokio::test]
async fn tag_options_report_alias_and_put_prefix_first() {
    let pool = crate::test_support::pool().await;
    let list = make_list(&pool, Owner::Instance, "Options").await;
    let other = make_list(&pool, Owner::Instance, "Other").await;
    let kind = make_kind(&pool, list, "Subject", "en").await;
    let other_kind = make_kind(&pool, other, "Subject", "en").await;
    let band = make_tag(&pool, list, kind, "hair band", "en").await;
    let long = make_tag(&pool, list, kind, "long hair", "en").await;
    let brown = make_tag(&pool, list, kind, "brown hair", "en").await;
    make_tag(&pool, other, other_kind, "hair outside", "en").await;
    add_alias(&pool, list, long, "very long hair").await;
    let mut conn = pool.acquire().await.unwrap();
    let hair = tag_options(&mut conn, &[list], "en", "hair", 20, &[])
        .await
        .unwrap();
    assert_eq!(
        hair.iter().map(|option| option.tag).collect::<Vec<_>>(),
        vec![band, brown, long]
    );
    assert!(hair.iter().all(|option| option.alias.is_none()));
    let very = tag_options(&mut conn, &[list], "en", "very", 20, &[])
        .await
        .unwrap();
    assert_eq!(very.len(), 1);
    assert_eq!(very[0].tag, long);
    assert_eq!(very[0].alias.as_deref(), Some("very long hair"));
    assert!(
        tag_options(&mut conn, &[list], "en", "", 20, &[])
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        tag_options(&mut conn, &[], "en", "hair", 20, &[])
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn rating_options_in_rating_order() {
    let pool = crate::test_support::pool().await;
    let mut conn = pool.acquire().await.unwrap();
    let result = rating_options(&mut conn, "EN").await.unwrap();
    assert_eq!(
        result
            .iter()
            .map(|option| (option.canonical.as_str(), option.name.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("general", "General"),
            ("sensitive", "Sensitive"),
            ("questionable", "Questionable"),
            ("explicit", "Explicit"),
        ]
    );
}

#[tokio::test]
async fn is_admin_reads_role_under_lock() {
    let pool = crate::test_support::pool().await;
    let admin = crate::users::create(
        &pool,
        "tag-read-admin",
        "$2b$hash",
        crate::users::Role::Admin,
    )
    .await
    .unwrap();
    let user = crate::users::create(&pool, "tag-read-user", "$2b$hash", crate::users::Role::User)
        .await
        .unwrap();
    let admin_hash = sakka_auth::sha256_hex("tag-read-admin-token");
    let user_hash = sakka_auth::sha256_hex("tag-read-user-token");
    crate::api_tokens::create(&pool, admin, "tag-read-admin", &admin_hash, "user", None)
        .await
        .unwrap();
    crate::api_tokens::create(&pool, user, "tag-read-user", &user_hash, "user", None)
        .await
        .unwrap();

    let crate::authorized::Begin::Granted(mut admin_write) = crate::authorized::begin(
        &pool,
        crate::grant_authority::GrantActor::Personal {
            user_id: admin,
            presenting_hash: &admin_hash,
        },
        crate::authorized::Scope::Credential,
    )
    .await
    .unwrap() else {
        panic!("admin credential write must be granted");
    };
    assert!(admin_write.is_admin().await.unwrap());
    admin_write.commit().await.unwrap();

    let crate::authorized::Begin::Granted(mut user_write) = crate::authorized::begin(
        &pool,
        crate::grant_authority::GrantActor::Personal {
            user_id: user,
            presenting_hash: &user_hash,
        },
        crate::authorized::Scope::Credential,
    )
    .await
    .unwrap() else {
        panic!("user credential write must be granted");
    };
    assert!(!user_write.is_admin().await.unwrap());
    user_write.commit().await.unwrap();

    let crate::authorized::Begin::Granted(mut global_write) = crate::authorized::begin(
        &pool,
        crate::grant_authority::GrantActor::GlobalToken,
        crate::authorized::Scope::Admin,
    )
    .await
    .unwrap() else {
        panic!("global admin write must be granted");
    };
    assert!(global_write.is_admin().await.unwrap());
    global_write.commit().await.unwrap();
}

#[tokio::test]
async fn editor_reads_fall_back_to_english() {
    let pool = crate::test_support::pool().await;
    let list = make_list(&pool, Owner::Instance, "Hair").await;
    let kind = make_kind(&pool, list, "Subject", "en").await;
    let mut tx = begin_write(&pool).await.unwrap();
    let tag = create_tag_in(&mut tx, list, kind, "Long hair", "en")
        .await
        .unwrap();
    add_alias_in(&mut tx, list, tag, "very long hair", "en")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut conn = pool.acquire().await.unwrap();

    let kind_rows = kinds(&mut conn, list, "de").await.unwrap();
    let subject = kind_rows.iter().find(|row| row.id == kind).unwrap();
    assert_eq!(subject.name, "Subject");
    let page = search_tags(
        &mut conn,
        list,
        "de",
        TagQuery {
            q: "very",
            kind: None,
            offset: 0,
            limit: 50,
        },
    )
    .await
    .unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.tags[0].name, "Long hair");
    // The editor lists aliases in the site's locale only, the locale alias
    // writes use.
    assert!(page.tags[0].aliases.is_empty());
    let options = tag_options(&mut conn, &[list], "de", "very", 20, &[])
        .await
        .unwrap();
    assert_eq!(options.len(), 1);
    assert_eq!(options[0].name, "Long hair");
    assert_eq!(options[0].alias.as_deref(), Some("very long hair"));
}

async fn search_names(
    conn: &mut crate::content_references::Connection,
    list: ListId,
    locale: &str,
    q: &str,
) -> Vec<String> {
    search_tags(
        conn,
        list,
        locale,
        TagQuery {
            q,
            kind: None,
            offset: 0,
            limit: 20,
        },
    )
    .await
    .unwrap()
    .tags
    .into_iter()
    .map(|tag| tag.name)
    .collect()
}

#[tokio::test]
async fn search_folds_case_in_sql_and_matches_canonical_names() {
    let pool = crate::test_support::pool().await;
    let list = make_list(&pool, Owner::Instance, "Paint").await;
    let kind = make_kind(&pool, list, "Medium", "en").await;
    let oil = make_tag(&pool, list, kind, "oil paint", "en").await;
    add_alias(&pool, list, oil, "Ölfarbe").await;
    make_tag(&pool, list, kind, "Cheveux longs", "fr").await;
    make_tag(&pool, list, kind, "a-b", "en").await;
    make_tag(&pool, list, kind, "cat", "en").await;
    let mut conn = pool.acquire().await.unwrap();

    // An other name typed exactly as stored is found on both databases;
    // SQLite folds only ASCII letters, so the pattern must fold the same way.
    assert_eq!(
        search_names(&mut conn, list, "en", "Ölfarbe").await,
        ["oil paint"]
    );
    let options = tag_options(&mut conn, &[list], "en", "Ölfarbe", 20, &[])
        .await
        .unwrap();
    assert_eq!(options.len(), 1);
    assert_eq!(options[0].alias.as_deref(), Some("Ölfarbe"));

    // A tag with no name in the locale or in English shows its canonical
    // name, which typed spaces still match.
    assert_eq!(
        search_names(&mut conn, list, "de", "cheveux longs").await,
        ["cheveux_longs"]
    );

    // Text made only of separators normalises to nothing and must not match
    // every canonical name.
    assert_eq!(search_names(&mut conn, list, "en", "-").await, ["a-b"]);
}

#[tokio::test]
async fn membership_reads_answer_per_list() {
    let pool = crate::test_support::pool().await;
    let list = make_list(&pool, Owner::Instance, "Mine").await;
    let other = make_list(&pool, Owner::Instance, "Other").await;
    let kind = make_kind(&pool, list, "Subject", "en").await;
    let other_kind = make_kind(&pool, other, "Subject", "en").await;
    let cat = make_tag(&pool, list, kind, "cat", "en").await;
    let dog = make_tag(&pool, list, kind, "dog", "en").await;
    let fox = make_tag(&pool, other, other_kind, "fox", "en").await;
    let mut conn = pool.acquire().await.unwrap();

    assert!(kind_in_list(&mut conn, list, kind).await.unwrap());
    assert!(!kind_in_list(&mut conn, list, other_kind).await.unwrap());
    assert!(
        tags_in_list(&mut conn, list, &[cat, dog, cat])
            .await
            .unwrap()
    );
    assert!(!tags_in_list(&mut conn, list, &[cat, fox]).await.unwrap());
    assert!(
        !tags_in_list(&mut conn, list, &[ribotag::TagId(i64::MAX)])
            .await
            .unwrap()
    );
    assert!(tags_in_list(&mut conn, list, &[]).await.unwrap());
}
