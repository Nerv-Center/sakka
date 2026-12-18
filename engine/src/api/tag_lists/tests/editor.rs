//! Kinds, tags, search and impact in the list editor.

use super::*;

#[tokio::test]
async fn kind_and_tag_of_another_list_are_404() {
    let (_tmp, state) = setup().await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let prefix = in_space(SHOP);
    let first = create_list(&state, &prefix, &shop, "Stock").await;
    let second = create_list(&state, &prefix, &shop, "Colours").await;
    let tag = create_tag(&state, &prefix, &shop, second, "red").await;
    let kind = general_kind(&state, second).await;
    let kinds_before = stored_kinds(&state, second).await;

    let kind_reply = patch(
        &state,
        &format!("{prefix}/{first}/kinds/{kind}"),
        &shop,
        json!({ "name": "Taken" }),
    )
    .await;
    assert_eq!(
        kind_reply.status,
        StatusCode::NOT_FOUND,
        "{}",
        kind_reply.text
    );
    assert_eq!(kind_reply.json["error"], "Kind not found");

    let tag_reply = patch(
        &state,
        &format!("{prefix}/{first}/tags/{tag}"),
        &shop,
        json!({ "name": "taken" }),
    )
    .await;
    assert_eq!(
        tag_reply.status,
        StatusCode::NOT_FOUND,
        "{}",
        tag_reply.text
    );
    assert_eq!(tag_reply.json["error"], "Tag not found");

    let delete_reply = delete(&state, &format!("{prefix}/{first}/tags/{tag}"), &shop).await;
    assert_eq!(
        delete_reply.status,
        StatusCode::NOT_FOUND,
        "{}",
        delete_reply.text
    );
    assert_eq!(delete_reply.json["error"], "Tag not found");

    assert_eq!(stored_kinds(&state, second).await, kinds_before);
    assert_eq!(
        stored_tag_names(&state, second).await,
        vec!["red".to_string()]
    );
}

#[tokio::test]
async fn narrowing_kind_with_several_tags_is_409() {
    let (_tmp, state) = setup().await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let prefix = in_space(SHOP);
    let list = create_list(&state, &prefix, &shop, "Colours").await;
    let red = create_tag(&state, &prefix, &shop, list, "red").await;
    let blue = create_tag(&state, &prefix, &shop, list, "blue").await;
    tagged_file(&state, "shop/a.png", &[red, blue]).await;
    tagged_file(&state, "shop/b.png", &[red, blue]).await;
    let kind = general_kind(&state, list).await;

    let reply = patch(
        &state,
        &format!("{prefix}/{list}/kinds/{kind}"),
        &shop,
        json!({ "cardinality": "one" }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::CONFLICT, "{}", reply.text);
    assert_eq!(
        reply.json["error"],
        "2 files carry two or more tags of this kind"
    );
    let kinds = stored_kinds(&state, list).await;
    assert_eq!(kinds.len(), 1);
    assert_eq!(kinds[0].2, "many");
}

#[tokio::test]
async fn merge_across_kinds_is_409() {
    let (_tmp, state) = setup().await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let prefix = in_space(SHOP);
    let list = create_list(&state, &prefix, &shop, "Colours").await;
    let red = create_tag(&state, &prefix, &shop, list, "red").await;
    let shade = ok(
        post(
            &state,
            &format!("{prefix}/{list}/kinds"),
            &shop,
            json!({ "name": "Shade", "cardinality": "many" }),
        )
        .await,
        "create kind",
    )["id"]
        .as_i64()
        .unwrap();
    let dark = ok(
        post(
            &state,
            &format!("{prefix}/{list}/tags"),
            &shop,
            json!({ "name": "dark", "kind": shade }),
        )
        .await,
        "create tag",
    )["id"]
        .as_i64()
        .unwrap();
    tagged_file(&state, "shop/a.png", &[red]).await;

    let reply = post(
        &state,
        &format!("{prefix}/{list}/tags/{red}/merge"),
        &shop,
        json!({ "into": dark }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::CONFLICT, "{}", reply.text);
    assert_eq!(
        reply.json["error"],
        "\"red\" and \"dark\" are of different kinds"
    );
    assert!(!reply.text.contains("TagId("), "{}", reply.text);
    assert_eq!(stored_tags(&state, "shop/a.png").await, vec![red]);
}

#[tokio::test]
async fn merge_closing_an_implication_cycle_is_409() {
    let (_tmp, state) = setup().await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let prefix = in_space(SHOP);
    let list = create_list(&state, &prefix, &shop, "Birds").await;
    let crow = create_tag(&state, &prefix, &shop, list, "crow").await;
    let rook = create_tag(&state, &prefix, &shop, list, "rook").await;
    let raven = create_tag(&state, &prefix, &shop, list, "raven").await;
    for (tag, implies) in [(crow, rook), (rook, raven)] {
        ok(
            patch(
                &state,
                &format!("{prefix}/{list}/tags/{tag}"),
                &shop,
                json!({ "add_implications": [implies] }),
            )
            .await,
            "patch tag",
        );
    }
    // The file also stores rook and raven, the tags crow implies.
    tagged_file(&state, "shop/a.png", &[crow]).await;
    let before = stored_tags(&state, "shop/a.png").await;

    let reply = post(
        &state,
        &format!("{prefix}/{list}/tags/{crow}/merge"),
        &shop,
        json!({ "into": raven }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::CONFLICT, "{}", reply.text);
    assert_eq!(
        reply.json["error"],
        "merging \"crow\" into \"raven\" would make \"raven\" imply itself"
    );
    assert!(!reply.text.contains("TagId("), "{}", reply.text);
    assert_eq!(stored_tags(&state, "shop/a.png").await, before);
}

#[tokio::test]
async fn implication_cycle_is_409() {
    let (_tmp, state) = setup().await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let prefix = in_space(SHOP);
    let list = create_list(&state, &prefix, &shop, "Colours").await;
    let red = create_tag(&state, &prefix, &shop, list, "red").await;
    let blue = create_tag(&state, &prefix, &shop, list, "blue").await;
    ok(
        patch(
            &state,
            &format!("{prefix}/{list}/tags/{red}"),
            &shop,
            json!({ "add_implications": [blue] }),
        )
        .await,
        "patch tag",
    );

    let reply = patch(
        &state,
        &format!("{prefix}/{list}/tags/{blue}"),
        &shop,
        json!({ "add_implications": [red] }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::CONFLICT, "{}", reply.text);
    assert_eq!(
        reply.json["error"],
        "\"blue\" cannot imply \"red\", because \"red\" already implies \"blue\""
    );
    assert!(!reply.text.contains("TagId("), "{}", reply.text);
}

#[tokio::test]
async fn damaged_rows_answer_500_without_ribotag_text() {
    let (_tmp, state) = setup().await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let prefix = in_space(SHOP);
    let list = create_list(&state, &prefix, &shop, "Colours").await;
    let red = create_tag(&state, &prefix, &shop, list, "red").await;
    let blue = create_tag(&state, &prefix, &shop, list, "blue").await;
    // A stored implication cycle: no route writes one, so opening the list's
    // vocabulary fails with Ribotag's own error, whose text names tag ids.
    for (tag, implies) in [(red, blue), (blue, red)] {
        sqlx::query(sakka_db::sq(
            "INSERT INTO list_tag_implications (tag_id, implies_tag_id) VALUES ($1, $2)",
        ))
        .bind(tag)
        .bind(implies)
        .execute(&state.pool)
        .await
        .unwrap();
    }

    let reply = patch(
        &state,
        &format!("{prefix}/{list}/tags/{red}"),
        &shop,
        json!({ "name": "crimson" }),
    )
    .await;
    assert_eq!(
        reply.status,
        StatusCode::INTERNAL_SERVER_ERROR,
        "{}",
        reply.text
    );
    assert_eq!(
        reply.json["error"],
        "Something went wrong on the server. Try again; if it repeats, check the server log."
    );
    assert!(!reply.text.contains("TagId("), "{}", reply.text);
}

#[tokio::test]
async fn tag_search_pages_and_filters_by_kind() {
    let (_tmp, state) = setup().await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let prefix = in_space(SHOP);
    let list = create_list(&state, &prefix, &shop, "Fruit").await;
    let other = create_list(&state, &prefix, &shop, "Other").await;
    for name in ["apple", "apricot", "banana"] {
        create_tag(&state, &prefix, &shop, list, name).await;
    }
    let people = ok(
        post(
            &state,
            &format!("{prefix}/{list}/kinds"),
            &shop,
            json!({ "name": "Grower", "cardinality": "many" }),
        )
        .await,
        "create kind",
    )["id"]
        .as_i64()
        .unwrap();
    ok(
        post(
            &state,
            &format!("{prefix}/{list}/tags"),
            &shop,
            json!({ "name": "alice", "kind": people }),
        )
        .await,
        "create tag of a kind",
    );
    let tags = format!("{prefix}/{list}/tags");

    let matching = ok(get(&state, &format!("{tags}?q=ap"), &shop).await, "search");
    assert_eq!(matching["total"], 2);
    let mut names: Vec<&str> = matching["tags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tag| tag["name"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["apple", "apricot"]);

    let first_page = ok(
        get(&state, &format!("{tags}?offset=0&limit=1"), &shop).await,
        "first page",
    );
    let second_page = ok(
        get(&state, &format!("{tags}?offset=1&limit=1"), &shop).await,
        "second page",
    );
    assert_eq!(first_page["total"], 4);
    assert_eq!(first_page["tags"].as_array().unwrap().len(), 1);
    assert_eq!(second_page["tags"].as_array().unwrap().len(), 1);
    assert_ne!(first_page["tags"][0]["id"], second_page["tags"][0]["id"]);

    let of_kind = ok(
        get(&state, &format!("{tags}?kind={people}"), &shop).await,
        "by kind",
    );
    assert_eq!(of_kind["total"], 1);
    assert_eq!(of_kind["tags"][0]["name"], "alice");
    assert_eq!(of_kind["tags"][0]["kind"], people);

    let foreign_kind = general_kind(&state, other).await;
    let foreign = get(&state, &format!("{tags}?kind={foreign_kind}"), &shop).await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND, "{}", foreign.text);
    assert_eq!(foreign.json["error"], "Kind not found");

    let long = get(&state, &format!("{tags}?q={}", "a".repeat(201)), &shop).await;
    assert_eq!(long.status, StatusCode::BAD_REQUEST, "{}", long.text);
    assert_eq!(long.json["error"], "invalid tag search");
}

#[tokio::test]
async fn patch_tag_applies_all_changes_or_none() {
    let (_tmp, state) = setup().await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let prefix = in_space(SHOP);
    let list = create_list(&state, &prefix, &shop, "Colours").await;
    let red = create_tag(&state, &prefix, &shop, list, "red").await;
    let blue = create_tag(&state, &prefix, &shop, list, "blue").await;
    let uri = format!("{prefix}/{list}/tags/{red}");

    // The rename succeeds on its own; the alias names another tag.
    let refused = patch(
        &state,
        &uri,
        &shop,
        json!({ "name": "crimson", "add_aliases": ["blue"] }),
    )
    .await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.text);
    assert_eq!(
        refused.json["error"],
        "\"blue\" already exists in this list"
    );
    assert_eq!(
        stored_tag_names(&state, list).await,
        vec!["blue".to_string(), "red".to_string()]
    );
    assert!(stored_aliases(&state, list, "red").await.is_empty());

    ok(
        patch(
            &state,
            &uri,
            &shop,
            json!({
                "name": "crimson",
                "add_aliases": ["scarlet", "ruby"],
                "add_implications": [blue],
            }),
        )
        .await,
        "patch tag",
    );
    assert_eq!(
        stored_tag_names(&state, list).await,
        vec!["blue".to_string(), "crimson".to_string()]
    );
    let mut aliases = stored_aliases(&state, list, "crimson").await;
    aliases.sort();
    assert_eq!(aliases, vec!["ruby".to_string(), "scarlet".to_string()]);
    let page = ok(
        get(&state, &format!("{prefix}/{list}/tags?q=crimson"), &shop).await,
        "search",
    );
    assert_eq!(
        page["tags"][0]["implies"],
        json!([{ "id": blue, "kind": general_kind(&state, list).await, "name": "blue" }])
    );
}

#[tokio::test]
async fn patch_tag_refused_addition_undoes_its_removals() {
    let (_tmp, state) = setup().await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let prefix = in_space(SHOP);
    let list = create_list(&state, &prefix, &shop, "Colours").await;
    let red = create_tag(&state, &prefix, &shop, list, "red").await;
    let blue = create_tag(&state, &prefix, &shop, list, "blue").await;
    let uri = format!("{prefix}/{list}/tags/{red}");
    ok(
        patch(
            &state,
            &uri,
            &shop,
            json!({ "add_aliases": ["scarlet"], "add_implications": [blue] }),
        )
        .await,
        "patch tag",
    );

    // The removals and the rename run before the refused alias.
    let refused = patch(
        &state,
        &uri,
        &shop,
        json!({
            "remove_aliases": ["scarlet"],
            "remove_implications": [blue],
            "name": "crimson",
            "add_aliases": ["blue"],
        }),
    )
    .await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.text);
    assert_eq!(
        stored_tag_names(&state, list).await,
        vec!["blue".to_string(), "red".to_string()]
    );
    assert_eq!(
        stored_aliases(&state, list, "red").await,
        vec!["scarlet".to_string()]
    );
    let page = ok(
        get(&state, &format!("{prefix}/{list}/tags?q=red"), &shop).await,
        "search",
    );
    assert_eq!(
        page["tags"][0]["implies"],
        json!([{ "id": blue, "kind": general_kind(&state, list).await, "name": "blue" }])
    );
}

#[tokio::test]
async fn patch_tag_swaps_an_alias_for_another_spelling() {
    let (_tmp, state) = setup().await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let prefix = in_space(SHOP);
    let list = create_list(&state, &prefix, &shop, "Colours").await;
    let red = create_tag(&state, &prefix, &shop, list, "red").await;
    let uri = format!("{prefix}/{list}/tags/{red}");
    ok(
        patch(&state, &uri, &shop, json!({ "add_aliases": ["rouge"] })).await,
        "add alias",
    );

    // "Rouge" normalizes as "rouge" does; adding it before the removal would
    // add nothing and then remove the only alias.
    ok(
        patch(
            &state,
            &uri,
            &shop,
            json!({ "remove_aliases": ["rouge"], "add_aliases": ["Rouge"] }),
        )
        .await,
        "swap alias",
    );
    assert_eq!(
        stored_aliases(&state, list, "red").await,
        vec!["Rouge".to_string()]
    );
}

#[tokio::test]
async fn patch_tag_refuses_more_than_100_changes() {
    let (_tmp, state) = setup().await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let prefix = in_space(SHOP);
    let list = create_list(&state, &prefix, &shop, "Colours").await;
    let red = create_tag(&state, &prefix, &shop, list, "red").await;
    let aliases: Vec<String> = (0..101).map(|n| format!("red {n}")).collect();

    let refused = patch(
        &state,
        &format!("{prefix}/{list}/tags/{red}"),
        &shop,
        json!({ "add_aliases": aliases }),
    )
    .await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.text);
    assert_eq!(refused.json["error"], "too many tag changes in one request");
    assert!(stored_aliases(&state, list, "red").await.is_empty());
}

#[tokio::test]
async fn impact_counts_hidden_spaces_without_names() {
    let (_tmp, state) = setup().await;
    let admin = admin(&state, "admin").await;
    let vault_admin = admin_of(&state, "vault-instance-admin", VAULT).await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let list = create_list(&state, ADMIN, &admin, "Characters").await;
    let tag = create_tag(&state, ADMIN, &admin, list, "alice").await;
    offer(&state, ADMIN, &admin, list, SHOP).await;
    offer(&state, ADMIN, &vault_admin, list, VAULT).await;
    attach(&state, &shop, SHOP, list).await;
    attach(&state, &vault_admin, VAULT, list).await;
    tagged_file(&state, "shop/a.png", &[tag]).await;
    tagged_file(&state, "vault-hidden/b.png", &[tag]).await;

    let tag_impact = get(&state, &format!("{ADMIN}/{list}/tags/{tag}/impact"), &admin).await;
    assert_eq!(tag_impact.status, StatusCode::OK, "{}", tag_impact.text);
    assert_eq!(tag_impact.json["visible_items"], 1);
    assert_eq!(tag_impact.json["other_items"], 1);
    assert!(!tag_impact.text.contains(VAULT), "{}", tag_impact.text);

    let list_impact = get(&state, &format!("{ADMIN}/{list}/delete-impact"), &admin).await;
    assert_eq!(list_impact.status, StatusCode::OK, "{}", list_impact.text);
    assert_eq!(list_impact.json["tags"], 1);
    assert_eq!(list_impact.json["visible_items"], 1);
    assert_eq!(list_impact.json["other_items"], 1);
    assert_eq!(list_impact.json["other_spaces"], 1);
    assert!(!list_impact.text.contains(VAULT), "{}", list_impact.text);

    let spaces = get(&state, &format!("{ADMIN}/{list}/spaces"), &admin).await;
    assert_eq!(spaces.status, StatusCode::OK, "{}", spaces.text);
    assert_eq!(
        spaces.json["spaces"],
        json!([{ "slug": SHOP, "name": SHOP, "offered": true, "added": true }])
    );
    assert_eq!(spaces.json["hidden_added"], 1);
    assert!(!spaces.text.contains(VAULT), "{}", spaces.text);
}

#[tokio::test]
async fn tag_impact_of_another_list_is_404() {
    let (_tmp, state) = setup().await;
    let shop = space_admin(&state, "shop-admin", SHOP).await;
    let root = admin(&state, "instance-admin").await;
    let prefix = in_space(SHOP);
    let mine = create_list(&state, &prefix, &shop, "Stock").await;
    let house = create_list(&state, ADMIN, &root, "House").await;
    let foreign = create_tag(&state, ADMIN, &root, house, "secret").await;

    // The store's impact read takes no list, so the handler's check is the
    // only thing that keeps another list's tag out.
    let reply = get(
        &state,
        &format!("{prefix}/{mine}/tags/{foreign}/impact"),
        &shop,
    )
    .await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{}", reply.text);
    assert_eq!(reply.json["error"], "Tag not found");

    let own = get(
        &state,
        &format!("{ADMIN}/{house}/tags/{foreign}/impact"),
        &root,
    )
    .await;
    assert_eq!(own.status, StatusCode::OK, "{}", own.text);
}
