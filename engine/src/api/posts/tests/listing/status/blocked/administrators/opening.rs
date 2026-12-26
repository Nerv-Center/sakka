//! Site administrators open the blocked posts their lists show, and save them
//! from the editor, until the block ends.
use super::*;
use crate::api::write_after_revocation::check_points;
use sakka_db::users::Role;

/// Every group of signed-in users, and whether it may open a blocked post.
const GROUPS: [(Role, Option<&str>, bool); 10] = [
    (Role::Admin, Some("author"), true),
    (Role::Admin, Some("editor"), true),
    (Role::Admin, Some("space-admin"), true),
    (Role::Admin, Some("reader"), false),
    (Role::Admin, None, false),
    (Role::User, Some("author"), false),
    (Role::User, Some("editor"), false),
    (Role::User, Some("space-admin"), false),
    (Role::User, Some("reader"), false),
    (Role::User, None, false),
];

fn uri(space: &str, slug: &str) -> String {
    format!("/api/spaces/{space}/general/posts/{slug}")
}

impl House {
    async fn put(&self, token: &str, uri: &str, body: Value, expected: StatusCode) -> Value {
        request(&self.state, put_request(uri, Some(token), body), expected).await
    }

    /// The user of `token` gets the same answer for the post as for one that
    /// does not exist, whether they read it or save it.
    async fn assert_missing(&self, token: &str, space: &str, slug: &str) {
        let mut answers = Vec::new();
        for slug in [slug, "no-such-post"] {
            let uri = uri(space, slug);
            let read = get_request(&uri, Some(token));
            let read = request(&self.state, read, StatusCode::NOT_FOUND).await;
            let edit = json!({"body": "Changed"});
            let saved = self.put(token, &uri, edit, StatusCode::NOT_FOUND).await;
            answers.push((read, saved));
        }
        assert_eq!(answers[0], answers[1], "{space}/{slug}");
    }

    fn file(&self, space: &str, slug: &str) -> String {
        let path = format!("content/{space}/general/{slug}.typ");
        std::fs::read_to_string(self.state.project_dir.join(path)).unwrap()
    }

    /// Make a blocked post a draft as the scheduler does when its time comes.
    async fn make_draft(&self, space: &str, slug: &str) {
        let path = format!("content/{space}/general/{slug}.typ");
        let drafted = self
            .file(space, slug)
            .replace("draft = false", "draft = true");
        std::fs::write(self.state.project_dir.join(path), drafted).unwrap();
        let mut tx = self.state.pool.begin().await.unwrap();
        sakka_db::post_schedules::block_file_post(&mut tx, space, "general", slug)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
}

#[tokio::test]
async fn only_an_administrator_who_may_write_opens_and_saves_a_blocked_post() {
    let house = house().await;
    let mut users = Vec::new();
    for (site, role, opens) in GROUPS {
        let name = format!("{site:?}-{}", role.unwrap_or("none")).to_lowercase();
        users.push((house.user(&name, site, role).await, name, opens));
    }
    for visibility in ["public", "private"] {
        sqlx::query("UPDATE spaces SET visibility=$1")
            .bind(visibility)
            .execute(&house.state.pool)
            .await
            .unwrap();
        for (token, name, opens) in &users {
            for space in SPACES {
                for slug in ["waiting", "draft"] {
                    house.assert_missing(token, space, slug).await;
                }
                for slug in ["blocked", "orphan"] {
                    if !opens {
                        house.assert_missing(token, space, slug).await;
                        continue;
                    }
                    let uri = uri(space, slug);
                    let body = format!("{visibility} {name}");
                    house
                        .put(token, &uri, json!({"body": body}), StatusCode::OK)
                        .await;
                    let post = house.get(token, &uri).await;
                    assert_eq!(post["body"].as_str().unwrap().trim(), body);
                    assert_eq!(post["publish_at"], DUE);
                    assert_eq!(post["schedule_blocked"], true);
                    assert_eq!(post["limited_editing"], true);
                    assert_eq!(post.get("last_editor"), None);
                }
            }
        }
    }
    for space in SPACES {
        for slug in ["waiting", "draft"] {
            assert!(house.file(space, slug).ends_with("Body\n"));
        }
        for slug in ["blocked", "orphan"] {
            let signed_out = get_request(&uri(space, slug), None);
            request(&house.state, signed_out, StatusCode::NOT_FOUND).await;
        }
    }
}

/// A private post is as good as missing for an administrator, also when only its
/// file or only its index row says that it is private.
#[tokio::test]
async fn a_private_blocked_post_does_not_open_to_an_administrator() {
    let house = house().await;
    let token = house.user("admin", Role::Admin, Some("space-admin")).await;
    for (visibility, indexed, opens) in [
        ("private", false, false),
        ("private", true, false),
        ("public", false, false),
        ("public", true, true),
        ("", true, false),
        ("unlisted", true, true),
    ] {
        house.set_visibility(visibility, indexed).await;
        for space in SPACES {
            for slug in ["blocked", "orphan"] {
                if !opens {
                    house.assert_missing(&token, space, slug).await;
                    continue;
                }
                let post = house.get(&token, &uri(space, slug)).await;
                assert_eq!(post["visibility"], visibility);
                assert_eq!(post["schedule_blocked"], true);
            }
        }
    }
}

/// The preview compiles the text it is sent, for everybody who may write.
#[tokio::test]
async fn an_administrator_previews_the_text_of_a_blocked_post() {
    let house = house().await;
    for (site, role, opens) in GROUPS {
        let name = format!("{site:?}-{}", role.unwrap_or("none")).to_lowercase();
        let token = house.user(&name, site, role).await;
        let writes = site == Role::Admin || !matches!(role, None | Some("reader"));
        let text = if opens {
            house.get(&token, &uri("wiki", "blocked")).await["body"].clone()
        } else {
            json!("Text")
        };
        let preview = post_request("/api/preview", Some(&token), json!({"body": text}));
        let expected = if writes {
            StatusCode::OK
        } else {
            StatusCode::FORBIDDEN
        };
        let answer = request(&house.state, preview, expected).await;
        assert_eq!(answer["html"].is_string(), writes, "{name}");
    }
}

/// The editor of an administrator gets nothing else about the post, and the
/// post stays where it is.
#[tokio::test]
async fn an_administrator_gets_only_the_text_of_a_blocked_post() {
    let house = house().await;
    let token = house.user("admin", Role::Admin, Some("space-admin")).await;
    for space in SPACES {
        for slug in ["blocked", "orphan"] {
            let mut answers = Vec::new();
            for slug in [slug, "no-such-post"] {
                let post = uri(space, slug);
                let mut trash = put_request(&post, Some(&token), json!({}));
                *trash.method_mut() = axum::http::Method::DELETE;
                let target = json!({"target_space": space, "target_category": "general"});
                let requests = [
                    get_request(&format!("{post}/contributors"), Some(&token)),
                    get_request(&format!("{post}/shares"), Some(&token)),
                    get_request(
                        &format!("/api/git/history/{space}/general/{slug}"),
                        Some(&token),
                    ),
                    get_request(
                        &format!("/api/admin/posts/{space}/general/{slug}/access"),
                        Some(&token),
                    ),
                    post_request(&format!("{post}/move"), Some(&token), target),
                    trash,
                ];
                let mut found = Vec::new();
                for sent in requests {
                    found.push(request(&house.state, sent, StatusCode::NOT_FOUND).await);
                }
                answers.push(found);
            }
            assert_eq!(answers[0], answers[1], "{space}/{slug}");
            assert!(house.file(space, slug).ends_with("Body\n"));
        }
    }
}

/// The editor shows which pages link to the open page. Whoever may not open the
/// page gets the answer for a missing one.
#[tokio::test]
async fn an_administrator_gets_the_links_to_a_blocked_page_they_may_open() {
    let house = house().await;
    let pool = &house.state.pool;
    let project = &house.state.project_dir;
    crate::api::posts::tests::listing::create_minimal_site_config(project);
    let (writer, _) = create_test_user(pool, "writer", Role::User).await;
    for space in SPACES {
        for (slug, draft) in [("public-link", false), ("draft-link", true)] {
            let file = project.join(format!("content/{space}/general/{slug}.typ"));
            let text = format!(
                "---\ntitle = \"{slug}\"\ndate = \"2026-10-27\"\ndraft = {draft}\n---\n[[blocked]] [[orphan]]\n"
            );
            std::fs::write(file, text).unwrap();
        }
    }
    sakka_db::posts::sync_from_dir(pool, &project.join("content"))
        .await
        .unwrap();
    sqlx::query("UPDATE posts SET author_id=$1 WHERE slug IN ('public-link','draft-link')")
        .bind(writer)
        .execute(pool)
        .await
        .unwrap();
    for (site, role, opens) in GROUPS {
        let name = format!("{site:?}-{}", role.unwrap_or("none")).to_lowercase();
        let token = house.user(&name, site, role).await;
        let mut listed = Vec::new();
        for space in SPACES {
            for (slug, found) in [("blocked", opens), ("orphan", opens), ("waiting", false)] {
                let mut answers = Vec::new();
                for slug in [slug, "no-such-post"] {
                    let uri = format!("/api/spaces/{space}/posts/{slug}/backlinks");
                    let expected = if found && slug != "no-such-post" {
                        StatusCode::OK
                    } else {
                        StatusCode::NOT_FOUND
                    };
                    let links = get_request(&uri, Some(&token));
                    answers.push(request(&house.state, links, expected).await);
                }
                if found {
                    let links = answers[0].as_array().unwrap();
                    listed.extend(links.iter().map(|link| link["slug"].clone()));
                } else {
                    assert_eq!(answers[0], answers[1], "{name} {space}/{slug}");
                }
            }
        }
        // The spaces share the names of these pages, and a link by name reaches
        // the page of one space.
        let expected = if opens { 2 } else { 0 };
        assert_eq!(listed, vec![json!("public-link"); expected], "{name}");
    }
}

/// The editor sends all fields with each save. A value that differs from the
/// stored one in another field than those of the text and the schedule refuses
/// the whole save.
#[tokio::test]
async fn an_administrator_changes_only_the_text_and_the_schedule_of_a_blocked_post() {
    let house = house().await;
    let token = house.user("admin", Role::Admin, Some("space-admin")).await;
    let empty = json!({
        "tags": [], "summary": "", "byline": "", "date": "2026-10-27", "visibility": "public",
        "sticky": false, "license": "", "cover": "", "parent_category": "", "parent_slug": "",
    });
    let filled = json!({
        "tags": ["one", "two"], "summary": "Summary", "byline": "Writer", "date": "2026-10-28",
        "visibility": "unlisted", "sticky": true, "license": "CC-BY-4.0", "cover": "cover.png",
        "parent_category": "general", "parent_slug": "waiting",
    });
    let edit = |title: &str, fields: &Value| {
        let mut form = json!({"title": title, "body": title, "draft": false, "publish_at": DUE});
        for (name, value) in fields.as_object().unwrap() {
            form[name] = value.clone();
        }
        form
    };
    for space in SPACES {
        let uri = uri(space, "blocked");
        for (stored, other) in [(&empty, &filled), (&filled, &empty)] {
            if stored == &filled {
                let fields = "draft = false\ntags = [\"one\", \"two\"]\nsummary = \"Summary\"\n\
                    byline = \" Writer \"\nvisibility = \"unlisted\"\nsticky = true\n\
                    license = \"CC-BY-4.0\"\ncover = \"cover.png\"\n\
                    parent_category = \"general\"\nparent_slug = \"waiting\"";
                let file = house
                    .file(space, "blocked")
                    .replace("draft = false", fields)
                    .replace("tags = []\n", "")
                    .replace("summary = \"\"\n", "")
                    .replace("2026-10-27", "2026-10-28");
                let path = format!("content/{space}/general/blocked.typ");
                std::fs::write(house.state.project_dir.join(path), file).unwrap();
            }
            let before = house.file(space, "blocked");
            let mut changes: Vec<_> = other
                .as_object()
                .unwrap()
                .iter()
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect();
            changes.push(("slug".to_owned(), json!("moved")));
            changes.push(("visibility".to_owned(), json!("private")));
            for (name, value) in changes {
                let mut form = edit("Refused", stored);
                form[&name] = value;
                form["publish_at"] = json!(NEW);
                let refused = house.put(&token, &uri, form, StatusCode::FORBIDDEN).await;
                assert_eq!(refused["error"], "Post author access required", "{name}");
                assert_eq!(house.file(space, "blocked"), before, "{name}");
            }
            house
                .put(&token, &uri, edit("Saved", stored), StatusCode::OK)
                .await;
            let post = house.get(&token, &uri).await;
            assert_eq!(post["title"], "Saved");
            assert_eq!(post["body"].as_str().unwrap().trim(), "Saved");
            assert_eq!(post["schedule_blocked"], true);
            assert_eq!(post["visibility"], stored["visibility"]);
        }
        let publish = json!({"draft": false, "publish_at": ""});
        house.put(&token, &uri, publish, StatusCode::OK).await;
        house
            .put(&token, &uri, json!({"tags": ["three"]}), StatusCode::OK)
            .await;
    }
}

/// The list and the post both say when an administrator may change only the text
/// and the schedule. Their own posts and drafts shared with them have no such
/// limit.
#[tokio::test]
async fn an_administrator_is_told_which_posts_they_may_change_only_in_part() {
    let house = house().await;
    let pool = &house.state.pool;
    let (admin, token) = create_test_user(pool, "admin", Role::Admin).await;
    for space in SPACES {
        grant_space_role(pool, admin, space, "editor").await;
    }
    sqlx::query("UPDATE posts SET author_id=$1 WHERE slug='orphan'")
        .bind(admin)
        .execute(pool)
        .await
        .unwrap();
    for space in ["wiki", "notes"] {
        house.make_draft(space, "blocked").await;
    }
    sakka_db::post_shares::add(pool, "wiki", "general", "blocked", admin)
        .await
        .unwrap();
    let mut limited = Vec::new();
    for space in SPACES {
        let rows = house
            .get(&token, &format!("/api/spaces/{space}/posts"))
            .await;
        let rows = rows.as_array().unwrap();
        assert_eq!(rows.len(), 2, "{space}");
        for row in rows {
            let slug = row["slug"].as_str().unwrap();
            let post = house.get(&token, &uri(space, slug)).await;
            assert_eq!(row.get("limited_editing"), post.get("limited_editing"));
            if row["limited_editing"] == true {
                limited.push(format!("{space}/{slug}"));
            }
        }
    }
    assert_eq!(limited, ["blog/blocked", "notes/blocked"]);
}

/// A draft an administrator makes keeps its time and its block, so that they
/// still find it.
#[tokio::test]
async fn a_blocked_post_stays_blocked_when_an_administrator_makes_it_a_draft() {
    for edit in [
        json!({"draft": true}),
        json!({"draft": true, "publish_at": DUE}),
    ] {
        let house = house().await;
        let token = house.user("admin", Role::Admin, Some("editor")).await;
        for space in SPACES {
            for slug in ["blocked", "orphan"] {
                let uri = uri(space, slug);
                house.put(&token, &uri, edit.clone(), StatusCode::OK).await;
                let post = house.get(&token, &uri).await;
                assert_eq!(post["draft"], true);
                assert_eq!(post["publish_at"], DUE);
                assert_eq!(post["schedule_blocked"], true);
                assert_eq!(post["limited_editing"], true);
            }
        }
        assert_eq!(house.listed(&token).await, all_blocked(), "{edit}");
    }
}

#[tokio::test]
async fn a_new_time_gives_the_post_back_to_its_author() {
    let house = house().await;
    let token = house.user("admin", Role::Admin, Some("editor")).await;
    for space in SPACES {
        for slug in ["blocked", "orphan"] {
            let time = json!({"publish_at": NEW});
            house
                .put(&token, &uri(space, slug), time, StatusCode::OK)
                .await;
            house.assert_missing(&token, space, slug).await;
            assert!(house.file(space, slug).contains(NEW));
        }
        grant_space_role(&house.state.pool, house.author, space, "author").await;
        let post = house.get(&house.author_token, &uri(space, "blocked")).await;
        assert_eq!(post["publish_at"], NEW);
        assert_eq!(post.get("schedule_blocked"), None);
    }
    assert_eq!(house.listed(&token).await, BTreeSet::new());
}

/// The scheduler made the post a draft. The editor sends all fields with the
/// new time, and turns the draft off.
#[tokio::test]
async fn a_new_time_schedules_a_blocked_post_that_was_made_a_draft() {
    let house = house().await;
    let token = house.user("admin", Role::Admin, Some("editor")).await;
    let form = json!({
        "title": "blocked", "body": "Body\n", "tags": [], "summary": "", "byline": "",
        "draft": false, "date": "2026-10-27", "publish_at": NEW, "visibility": "public",
        "sticky": false, "license": "", "cover": "", "parent_category": "", "parent_slug": "",
    });
    for space in SPACES {
        let uri = uri(space, "blocked");
        house.make_draft(space, "blocked").await;
        assert_eq!(house.get(&token, &uri).await["draft"], true);
        house.put(&token, &uri, form.clone(), StatusCode::OK).await;
        house.assert_missing(&token, space, "blocked").await;

        grant_space_role(&house.state.pool, house.author, space, "author").await;
        let post = house.get(&house.author_token, &uri).await;
        assert_eq!(post["publish_at"], NEW);
        assert_eq!(post["draft"], false);
        assert_eq!(post.get("schedule_blocked"), None);
    }
}

/// Also when the scheduler has made the post a draft. An edit that keeps the
/// draft and its time does not end the block.
#[tokio::test]
async fn an_administrator_publishes_a_blocked_post_and_keeps_it_open() {
    let house = house().await;
    let token = house.user("admin", Role::Admin, Some("author")).await;
    for space in SPACES {
        house.make_draft(space, "orphan").await;
        for slug in ["blocked", "orphan"] {
            let uri = uri(space, slug);
            let draft = slug == "orphan";
            let edit = json!({"title": "Edited", "draft": draft, "publish_at": DUE});
            house.put(&token, &uri, edit, StatusCode::OK).await;
            let post = house.get(&token, &uri).await;
            assert_eq!(post["draft"], draft);
            assert_eq!(post["schedule_blocked"], true);

            let publish = json!({"draft": false, "publish_at": ""});
            house.put(&token, &uri, publish, StatusCode::OK).await;
            let post = house.get(&token, &uri).await;
            assert_eq!(post["draft"], false);
            assert_eq!(post["title"], "Edited");
            assert_eq!(post.get("schedule_blocked"), None);
            assert_eq!(post.get("limited_editing"), None);
            let edit = json!({"title": "Edited again"});
            house.put(&token, &uri, edit, StatusCode::OK).await;
        }
    }
}

/// The author sets a new time while the save of an administrator is on its way.
#[tokio::test]
async fn a_save_that_comes_after_the_end_of_the_block_finds_no_post() {
    let house = house().await;
    let token = house.user("admin", Role::Admin, Some("editor")).await;
    let edit = json!({"body": "Changed"});
    let hit = {
        let armed = check_points::count("admin");
        house
            .put(&token, &uri("wiki", "orphan"), edit.clone(), StatusCode::OK)
            .await;
        let hits = armed.hits();
        hits.iter().position(|hit| *hit == "after-gate").unwrap()
    };
    let missing = house
        .put(
            &token,
            &uri("wiki", "no-such-post"),
            edit.clone(),
            StatusCode::NOT_FOUND,
        )
        .await;

    let (_armed, pause) = check_points::pause_at("admin", hit);
    let state = house.state.clone();
    let save = tokio::spawn(async move {
        let save = put_request(&uri("wiki", "blocked"), Some(&token), edit);
        request(&state, save, StatusCode::NOT_FOUND).await
    });
    let (_, label) = pause.started.await.unwrap();
    assert_eq!(label, "after-gate");
    grant_space_role(&house.state.pool, house.author, "wiki", "author").await;
    house
        .put(
            &house.author_token,
            &uri("wiki", "blocked"),
            json!({"publish_at": NEW}),
            StatusCode::OK,
        )
        .await;
    pause.resume.send(()).unwrap();

    assert_eq!(save.await.unwrap(), missing);
    let file = house.file("wiki", "blocked");
    assert!(
        file.contains(NEW) && file.trim_end().ends_with("Body"),
        "{file}"
    );
}

/// A post with a document record follows the rules of its record.
#[tokio::test]
async fn an_address_of_a_document_record_does_not_open_to_an_administrator() {
    let desk = desk().await;
    let pool = &desk.state.pool;
    let (admin, token) = create_test_user(pool, "admin", Role::Admin).await;
    grant_space_role(pool, admin, "news", "editor").await;
    let filed = uri("news", "filed");
    let post = desk.get(Some(&token), &filed).await;
    assert_eq!(post["schedule_blocked"], true);
    sqlx::query(
        "INSERT INTO post_route_reservations(space,category,slug,post_id,category_key,slug_key) \
         VALUES('news','general','filed',$1,'general','filed')",
    )
    .bind(&desk.record.post_id)
    .execute(pool)
    .await
    .unwrap();
    let read = get_request(&filed, Some(&token));
    request(&desk.state, read, StatusCode::NOT_FOUND).await;
}

/// The lists show the records of a blog only, so in a space that is no blog any
/// more nothing else leaves out the post at the address of a record.
#[tokio::test]
async fn an_address_of_a_document_record_is_not_listed_or_counted_for_an_administrator() {
    let desk = desk().await;
    let pool = &desk.state.pool;
    let (admin, token) = create_test_user(pool, "admin", Role::Admin).await;
    grant_space_role(pool, admin, "news", "editor").await;
    assert_eq!(desk.blocked(&token).await, ["edited", "filed"]);
    sqlx::query("UPDATE spaces SET space_type='wiki' WHERE slug='news'")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(desk.blocked(&token).await, ["filed"]);
    sqlx::query(
        "INSERT INTO post_route_reservations(space,category,slug,post_id,category_key,slug_key) \
         VALUES('news','general','filed',$1,'general','filed')",
    )
    .bind(&desk.record.post_id)
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(desk.blocked(&token).await, Vec::<String>::new());
    let rows = desk.get(Some(&token), "/api/spaces/news/posts").await;
    assert_eq!(rows, json!([]));
}
