//! Deleting lists, deleting and merging tags, and withdrawing offers while
//! other spaces use a list.

use super::*;

/// A list `shop` owns with the tags `a` and `b`, offered to and added by
/// `tea`, with `tea/file.png` carrying `a`. Returns (list, a, b).
async fn shop_list_used_by_tea(state: &Arc<AppState>, shop: &str, tea: &str) -> (i64, i64, i64) {
    let prefix = in_space(SHOP);
    let list = create_list(state, &prefix, shop, "Stock").await;
    let a = create_tag(state, &prefix, shop, list, "a").await;
    let b = create_tag(state, &prefix, shop, list, "b").await;
    offer(state, &prefix, shop, list, TEA).await;
    attach(state, tea, TEA, list).await;
    tagged_file(state, "tea/file.png", &[a]).await;
    (list, a, b)
}

#[tokio::test]
async fn delete_list_refused_for_rating() {
    let (_tmp, state) = setup().await;
    let admin = admin(&state, "admin").await;
    let rating = {
        let mut conn = state.pool.acquire().await.unwrap();
        sakka_db::tag_lists::rating_list(&mut conn).await.unwrap().0
    };

    let reply = delete(&state, &format!("{ADMIN}/{rating}"), &admin).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.text);
    assert!(stored_list(&state, rating).await.is_some());

    let shown = ok(
        get(&state, &format!("{ADMIN}/{rating}"), &admin).await,
        "Rating",
    );
    assert_eq!(shown["builtin"], "rating");
    assert_eq!(shown["can_delete_or_merge"], false);
}

#[tokio::test]
async fn space_admin_deletes_list_no_other_space_uses() {
    let (_tmp, state) = setup().await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let prefix = in_space(SHOP);
    let list = create_list(&state, &prefix, &shop, "Stock").await;
    let tag = create_tag(&state, &prefix, &shop, list, "a").await;
    tagged_file(&state, "shop/file.png", &[tag]).await;

    let shown = ok(
        get(&state, &format!("{prefix}/{list}"), &shop).await,
        "editor",
    );
    assert_eq!(shown["can_delete_or_merge"], true);

    ok(
        delete(&state, &format!("{prefix}/{list}"), &shop).await,
        "delete list",
    );
    assert!(stored_list(&state, list).await.is_none());
    assert!(stored_tags(&state, "shop/file.png").await.is_empty());
}

#[tokio::test]
async fn space_admin_cannot_delete_list_another_space_added() {
    let (_tmp, state) = setup().await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let tea = space_admin(&state, "tea-admin", TEA).await;
    let prefix = in_space(SHOP);
    let list = create_list(&state, &prefix, &shop, "Stock").await;
    offer(&state, &prefix, &shop, list, TEA).await;
    attach(&state, &tea, TEA, list).await;

    let shown = ok(
        get(&state, &format!("{prefix}/{list}"), &shop).await,
        "editor",
    );
    assert_eq!(shown["can_delete_or_merge"], false);
    assert_eq!(shown["other_spaces_using"], 1);

    let reply = delete(&state, &format!("{prefix}/{list}"), &shop).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.text);
    assert!(stored_list(&state, list).await.is_some());
    assert_eq!(
        stored_attachments(&state, list).await,
        vec![TEA.to_string()]
    );
}

#[tokio::test]
async fn space_admin_cannot_delete_list_after_withdrawing_while_other_files_carry_tags() {
    let (_tmp, state) = setup().await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let tea = space_admin(&state, "tea-admin", TEA).await;
    let (list, a, _) = shop_list_used_by_tea(&state, &shop, &tea).await;
    let prefix = in_space(SHOP);

    ok(
        delete(&state, &format!("{prefix}/{list}/offers/{TEA}"), &shop).await,
        "withdraw",
    );
    let reply = delete(&state, &format!("{prefix}/{list}"), &shop).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.text);
    assert!(stored_list(&state, list).await.is_some());
    assert_eq!(stored_tags(&state, "tea/file.png").await, vec![a]);
}

#[tokio::test]
async fn space_admin_cannot_delete_or_merge_tag_in_list_another_space_uses() {
    let (_tmp, state) = setup().await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let tea = space_admin(&state, "tea-admin", TEA).await;
    let (list, a, b) = shop_list_used_by_tea(&state, &shop, &tea).await;
    let prefix = in_space(SHOP);

    let deleted = delete(&state, &format!("{prefix}/{list}/tags/{a}"), &shop).await;
    assert_eq!(deleted.status, StatusCode::FORBIDDEN, "{}", deleted.text);

    let merged = post(
        &state,
        &format!("{prefix}/{list}/tags/{a}/merge"),
        &shop,
        json!({ "into": b }),
    )
    .await;
    assert_eq!(merged.status, StatusCode::FORBIDDEN, "{}", merged.text);

    assert_eq!(stored_tags(&state, "tea/file.png").await, vec![a]);
    assert_eq!(
        stored_tag_names(&state, list).await,
        vec!["a".to_string(), "b".to_string()]
    );
}

#[tokio::test]
async fn withdraw_stays_allowed_for_space_admin() {
    let (_tmp, state) = setup().await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let tea = space_admin(&state, "tea-admin", TEA).await;
    let (list, a, _) = shop_list_used_by_tea(&state, &shop, &tea).await;
    let prefix = in_space(SHOP);

    ok(
        delete(&state, &format!("{prefix}/{list}/offers/{TEA}"), &shop).await,
        "withdraw",
    );
    assert!(stored_offers(&state, list).await.is_empty());
    assert!(stored_attachments(&state, list).await.is_empty());
    // The tea file keeps its tag, hidden until the list is added again.
    assert_eq!(stored_tags(&state, "tea/file.png").await, vec![a]);
}

#[tokio::test]
async fn instance_admin_deletes_public_space_list_another_space_added() {
    let (_tmp, state) = setup().await;
    let admin = admin(&state, "admin").await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let tea = space_admin(&state, "tea-admin", TEA).await;
    let (list, _, _) = shop_list_used_by_tea(&state, &shop, &tea).await;
    let prefix = in_space(SHOP);

    let shown = ok(
        get(&state, &format!("{prefix}/{list}"), &admin).await,
        "editor",
    );
    assert_eq!(shown["can_delete_or_merge"], true);

    ok(
        delete(&state, &format!("{prefix}/{list}"), &admin).await,
        "delete list",
    );
    assert!(stored_list(&state, list).await.is_none());
    assert!(stored_tags(&state, "tea/file.png").await.is_empty());
}

#[tokio::test]
async fn instance_admin_merges_tag_in_public_space_list_another_space_uses() {
    let (_tmp, state) = setup().await;
    let admin = admin(&state, "admin").await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let tea = space_admin(&state, "tea-admin", TEA).await;
    let (list, a, b) = shop_list_used_by_tea(&state, &shop, &tea).await;
    let prefix = in_space(SHOP);

    ok(
        post(
            &state,
            &format!("{prefix}/{list}/tags/{a}/merge"),
            &admin,
            json!({ "into": b }),
        )
        .await,
        "merge",
    );
    assert_eq!(stored_tags(&state, "tea/file.png").await, vec![b]);
    assert_eq!(stored_tag_names(&state, list).await, vec!["b".to_string()]);
}

#[tokio::test]
async fn instance_admin_without_role_cannot_reach_private_space_list() {
    let (_tmp, state) = setup().await;
    let admin = admin(&state, "admin").await;
    let vault = space_admin(&state, "vault-admin", VAULT).await;
    let prefix = in_space(VAULT);
    let list = create_list(&state, &prefix, &vault, "Secrets").await;

    let shown = get(&state, &format!("{prefix}/{list}"), &admin).await;
    assert_eq!(shown.status, StatusCode::NOT_FOUND, "{}", shown.text);
    let deleted = delete(&state, &format!("{prefix}/{list}"), &admin).await;
    assert_eq!(deleted.status, StatusCode::NOT_FOUND, "{}", deleted.text);
    let by_admin_path = delete(&state, &format!("{ADMIN}/{list}"), &admin).await;
    assert_eq!(
        by_admin_path.status,
        StatusCode::NOT_FOUND,
        "{}",
        by_admin_path.text
    );
    assert!(stored_list(&state, list).await.is_some());
}
