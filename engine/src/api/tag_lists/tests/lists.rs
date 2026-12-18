//! The list pages, offers, attachments and which prefix reaches which list.

use super::*;

#[tokio::test]
async fn instance_admin_creates_and_offers_list() {
    let (_tmp, state) = setup().await;
    let admin = admin(&state, "admin").await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;

    let list = create_list(&state, ADMIN, &admin, "Characters").await;
    offer(&state, ADMIN, &admin, list, SHOP).await;

    let page = ok(get(&state, ADMIN, &admin).await, "instance lists");
    let found = row(&page["lists"], list);
    assert_eq!(found["name"], "Characters");
    assert_eq!(found["builtin"], Value::Null);
    assert_eq!(found["offered_to"], json!([{ "slug": SHOP, "name": SHOP }]));
    assert_eq!(found["hidden_offers"], 0);
    assert_eq!(found["offered_to_all"], false);

    let space_page = ok(get(&state, &in_space(SHOP), &shop).await, "space lists");
    let offered = row(&space_page["offered"], list);
    assert_eq!(offered["owner"], json!({ "kind": "instance" }));
    assert!(!has_row(&space_page["lists"], list));
    assert_eq!(stored_offers(&state, list).await, vec![SHOP.to_string()]);
}

#[tokio::test]
async fn space_admin_adds_offered_list() {
    let (_tmp, state) = setup().await;
    let admin = admin(&state, "admin").await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let list = create_list(&state, ADMIN, &admin, "Characters").await;
    offer(&state, ADMIN, &admin, list, SHOP).await;

    attach(&state, &shop, SHOP, list).await;

    let page = ok(get(&state, &in_space(SHOP), &shop).await, "space lists");
    assert!(has_row(&page["lists"], list));
    assert!(!has_row(&page["offered"], list));
    assert_eq!(
        stored_attachments(&state, list).await,
        vec![SHOP.to_string()]
    );

    let count = ok(
        get(
            &state,
            &format!("{}/{list}/attachment", in_space(SHOP)),
            &shop,
        )
        .await,
        "attachment",
    );
    assert_eq!(count, json!({ "media_items": 0 }));
}

#[tokio::test]
async fn space_admin_cannot_add_unoffered_list() {
    let (_tmp, state) = setup().await;
    let admin = admin(&state, "admin").await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let list = create_list(&state, ADMIN, &admin, "Characters").await;

    let reply = send(
        &state,
        Method::POST,
        &format!("{}/{list}/attachment", in_space(SHOP)),
        &shop,
        None,
    )
    .await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{}", reply.text);
    assert_eq!(reply.json["error"], "Tag list not found");
    assert!(stored_attachments(&state, list).await.is_empty());
}

#[tokio::test]
async fn space_admin_cannot_edit_instance_list() {
    let (_tmp, state) = setup().await;
    let admin = admin(&state, "admin").await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let list = create_list(&state, ADMIN, &admin, "Characters").await;
    offer(&state, ADMIN, &admin, list, SHOP).await;
    attach(&state, &shop, SHOP, list).await;

    let under_space = patch(
        &state,
        &format!("{}/{list}", in_space(SHOP)),
        &shop,
        json!({ "name": "Taken" }),
    )
    .await;
    assert_eq!(
        under_space.status,
        StatusCode::NOT_FOUND,
        "{}",
        under_space.text
    );
    assert_eq!(under_space.json["error"], "Tag list not found");

    let under_admin = patch(
        &state,
        &format!("{ADMIN}/{list}"),
        &shop,
        json!({ "name": "Taken" }),
    )
    .await;
    assert_eq!(
        under_admin.status,
        StatusCode::FORBIDDEN,
        "{}",
        under_admin.text
    );

    assert_eq!(stored_list(&state, list).await.unwrap().name, "Characters");
}

#[tokio::test]
async fn space_admin_cannot_edit_other_space_list() {
    let (_tmp, state) = setup().await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let tea = space_admin(&state, "tea-admin", TEA).await;
    let list = create_list(&state, &in_space(TEA), &tea, "Blends").await;

    let reply = patch(
        &state,
        &format!("{}/{list}", in_space(SHOP)),
        &shop,
        json!({ "name": "Taken" }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{}", reply.text);
    assert_eq!(reply.json["error"], "Tag list not found");
    assert_eq!(stored_list(&state, list).await.unwrap().name, "Blends");
}

#[tokio::test]
async fn offer_to_hidden_space_is_404() {
    let (_tmp, state) = setup().await;
    let admin = admin(&state, "admin").await;
    let list = create_list(&state, ADMIN, &admin, "Characters").await;

    let hidden = send(
        &state,
        Method::POST,
        &format!("{ADMIN}/{list}/offers/{VAULT}"),
        &admin,
        None,
    )
    .await;
    let missing = send(
        &state,
        Method::POST,
        &format!("{ADMIN}/{list}/offers/no-such-space"),
        &admin,
        None,
    )
    .await;
    assert_eq!(hidden.status, StatusCode::NOT_FOUND, "{}", hidden.text);
    assert_eq!(hidden.status, missing.status);
    assert_eq!(hidden.json, missing.json);
    assert_eq!(hidden.json["error"], "Space not found");
    assert!(stored_offers(&state, list).await.is_empty());
}

#[tokio::test]
async fn space_lists_name_only_visible_owner_spaces() {
    let (_tmp, state) = setup().await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let tea = space_admin(&state, "tea-admin", TEA).await;
    let vault = space_admin(&state, "vault-admin", VAULT).await;
    let blends = create_list(&state, &in_space(TEA), &tea, "Blends").await;
    offer(&state, &in_space(TEA), &tea, blends, SHOP).await;
    let secrets = create_list(&state, &in_space(VAULT), &vault, "Secrets").await;
    offer(&state, &in_space(VAULT), &vault, secrets, SHOP).await;
    let own = create_list(&state, &in_space(SHOP), &shop, "Stock").await;

    let reply = get(&state, &in_space(SHOP), &shop).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let page = &reply.json;
    assert_eq!(
        row(&page["offered"], blends)["owner"],
        json!({ "kind": "space", "slug": TEA, "name": TEA })
    );
    assert_eq!(
        row(&page["offered"], secrets)["owner"],
        json!({ "kind": "hidden_space" })
    );
    assert_eq!(
        row(&page["lists"], own)["owner"],
        json!({ "kind": "this_space" })
    );
    assert!(
        !reply.text.contains(VAULT),
        "the page names a space the caller cannot see: {}",
        reply.text
    );
}

#[tokio::test]
async fn admin_tag_lists_hide_offers_to_unseen_spaces() {
    let (_tmp, state) = setup().await;
    let admin = admin(&state, "admin").await;
    let vault_admin = admin_of(&state, "vault-instance-admin", VAULT).await;
    let list = create_list(&state, ADMIN, &admin, "Characters").await;
    offer(&state, ADMIN, &vault_admin, list, VAULT).await;

    let reply = get(&state, ADMIN, &admin).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let found = row(&reply.json["lists"], list);
    assert_eq!(found["offered_to"], json!([]));
    assert_eq!(found["hidden_offers"], 1);
    assert!(
        !reply.text.contains(VAULT),
        "the page names a space the caller cannot see: {}",
        reply.text
    );

    let seen = ok(get(&state, ADMIN, &vault_admin).await, "instance lists");
    let found = row(&seen["lists"], list);
    assert_eq!(
        found["offered_to"],
        json!([{ "slug": VAULT, "name": VAULT }])
    );
    assert_eq!(found["hidden_offers"], 0);
}

#[tokio::test]
async fn space_path_editor_refuses_instance_list() {
    let (_tmp, state) = setup().await;
    let admin = admin(&state, "admin").await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let list = create_list(&state, ADMIN, &admin, "Characters").await;
    offer(&state, ADMIN, &admin, list, SHOP).await;
    attach(&state, &shop, SHOP, list).await;

    for token in [&shop, &admin] {
        let reply = get(&state, &format!("{}/{list}", in_space(SHOP)), token).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{}", reply.text);
        assert_eq!(reply.json["error"], "Tag list not found");
    }
}

#[tokio::test]
async fn admin_path_editor_refuses_space_list() {
    let (_tmp, state) = setup().await;
    let admin = admin(&state, "admin").await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let list = create_list(&state, &in_space(SHOP), &shop, "Stock").await;

    let reply = get(&state, &format!("{ADMIN}/{list}"), &admin).await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{}", reply.text);
    assert_eq!(reply.json["error"], "Tag list not found");

    let under_space = ok(
        get(&state, &format!("{}/{list}", in_space(SHOP)), &admin).await,
        "space editor",
    );
    assert_eq!(under_space["owner"], "space");
}

#[tokio::test]
async fn offered_to_all_route_is_instance_only() {
    let (_tmp, state) = setup().await;
    let admin = admin(&state, "admin").await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let list = create_list(&state, &in_space(SHOP), &shop, "Stock").await;

    let reply = put(
        &state,
        &format!("{ADMIN}/{list}/offered-to-all"),
        &admin,
        json!({ "on": true }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{}", reply.text);
    assert_eq!(reply.json["error"], "Tag list not found");
    assert!(!stored_list(&state, list).await.unwrap().offered_to_all);

    let instance = create_list(&state, ADMIN, &admin, "Characters").await;
    ok(
        put(
            &state,
            &format!("{ADMIN}/{instance}/offered-to-all"),
            &admin,
            json!({ "on": true }),
        )
        .await,
        "offer to all",
    );
    assert!(stored_list(&state, instance).await.unwrap().offered_to_all);
}
