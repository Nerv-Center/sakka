use super::*;
use crate::{Pool, test_support};

async fn space(pool: &Pool, slug: &str, visibility: &str, cover: &str, video: &str) {
    sqlx::query(crate::sq(
        "INSERT INTO spaces (slug, name, visibility, cover, cover_video)
         VALUES ($1, $2, $3, $4, $5)",
    ))
    .bind(slug)
    .bind(slug)
    .bind(visibility)
    .bind(cover)
    .bind(video)
    .execute(pool)
    .await
    .unwrap();
}

async fn category(pool: &Pool, space: &str, slug: &str, icon: &str) {
    sqlx::query(crate::sq(
        "INSERT INTO categories (space, slug, name, icon) VALUES ($1, $2, $3, $4)",
    ))
    .bind(space)
    .bind(slug)
    .bind(slug)
    .bind(icon)
    .execute(pool)
    .await
    .unwrap();
}

/// Record the move of a file without a media row.
async fn move_file(pool: &Pool, actor: Option<i64>, from: &str, to: &str) {
    let mut tx = begin(pool).await.unwrap();
    record(&mut tx, actor, &[(from, to)], &[]).await.unwrap();
    tx.commit().await.unwrap();
}

/// The cover and cover video of `slug`.
async fn covers(pool: &Pool, slug: &str) -> [String; 2] {
    let row = crate::spaces::get(pool, slug).await.unwrap().unwrap();
    [row.cover.unwrap(), row.cover_video.unwrap()]
}

/// Every category as `space/category: icon`.
async fn icons(pool: &Pool) -> Vec<String> {
    let rows = crate::categories::list_all(pool).await.unwrap();
    rows.into_iter()
        .map(|row| format!("{}/{}: {}", row.space, row.slug, row.icon.unwrap()))
        .collect()
}

#[tokio::test]
async fn covers_and_icons_keep_the_file_that_was_moved() {
    let pool = test_support::pool().await;
    space(&pool, "blog", "public", "blog/old.jpg", "blog/old.jpg").await;
    space(&pool, "shop", "private", "blog/old.jpg", "shop/loop.webm").await;
    space(&pool, "wiki", "public", "old.jpg", "wiki/old.jpg").await;
    category(&pool, "blog", "news", "blog/old.jpg").await;
    category(&pool, "blog", "notes", "blog/old.jpg.png").await;
    category(&pool, "wiki", "help", "blog/old.jpg").await;

    let admin = crate::users::create(&pool, "admin", "$2b$hash", crate::users::Role::Admin)
        .await
        .unwrap();

    move_file(&pool, Some(admin), "blog/old.jpg", "blog/new.jpg").await;

    assert_eq!(covers(&pool, "blog").await, ["blog/new.jpg"; 2]);
    assert_eq!(
        covers(&pool, "shop").await,
        ["blog/new.jpg", "shop/loop.webm"]
    );
    assert_eq!(covers(&pool, "wiki").await, ["old.jpg", "wiki/old.jpg"]);
    assert_eq!(
        icons(&pool).await,
        [
            "blog/news: blog/new.jpg",
            "blog/notes: blog/old.jpg.png",
            "wiki/help: blog/new.jpg",
        ]
    );
    let audit = crate::audit::list(&pool, 10, 0).await.unwrap();
    let mut changed: Vec<_> = audit
        .iter()
        .map(|row| {
            assert_eq!(row.user_id, Some(admin));
            let detail = row.detail.as_deref();
            assert_eq!(
                detail,
                Some("File renamed from blog/old.jpg to blog/new.jpg")
            );
            (row.action.as_str(), row.resource_id.as_deref().unwrap())
        })
        .collect();
    changed.sort();
    assert_eq!(
        changed,
        [
            ("category.update", "blog/news"),
            ("category.update", "wiki/help"),
            ("space.update", "blog"),
            ("space.update", "shop"),
        ]
    );
}

#[tokio::test]
async fn only_a_private_space_itself_follows_a_file_into_it() {
    let pool = test_support::pool().await;
    for (slug, visibility) in [
        ("blog", "public"),
        ("other", "private"),
        ("shop", "private"),
    ] {
        space(&pool, slug, visibility, "blog/old.jpg", "blog/old.jpg").await;
        category(&pool, slug, "news", "blog/old.jpg").await;
    }

    move_file(&pool, None, "blog/old.jpg", "shop/new.jpg").await;

    for slug in ["blog", "other"] {
        assert_eq!(covers(&pool, slug).await, ["blog/old.jpg"; 2], "{slug}");
    }
    assert_eq!(covers(&pool, "shop").await, ["shop/new.jpg"; 2]);
    assert_eq!(
        icons(&pool).await,
        [
            "blog/news: blog/old.jpg",
            "other/news: blog/old.jpg",
            "shop/news: shop/new.jpg",
        ]
    );
    // Out of the private space again, into one that everyone can read.
    move_file(&pool, None, "shop/new.jpg", "blog/last.jpg").await;
    assert_eq!(covers(&pool, "shop").await, ["blog/last.jpg"; 2]);
}

/// A move of a file that no space uses leaves the build that is running valid.
#[tokio::test]
async fn a_file_that_no_space_uses_changes_no_public_content() {
    let pool = test_support::pool().await;
    space(&pool, "blog", "public", "blog/cover.jpg", "blog/loop.webm").await;
    category(&pool, "blog", "news", "blog/icon.png").await;
    let before = crate::build_revision::read(&pool).await.unwrap();
    move_file(&pool, None, "blog/old.jpg", "blog/new.jpg").await;
    assert_eq!(crate::build_revision::read(&pool).await.unwrap(), before);
}

/// The server process of a transaction.
#[cfg(feature = "postgres")]
async fn backend(tx: &mut crate::WriteTransaction) -> i32 {
    sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut ***tx)
        .await
        .unwrap()
}

#[cfg(feature = "postgres")]
#[tokio::test]
async fn two_moves_that_change_each_others_space_both_end() {
    let pool = test_support::pool().await;
    space(&pool, "blog", "public", "wiki/old.jpg", "").await;
    space(&pool, "wiki", "public", "blog/old.jpg", "").await;
    let one_move = async |own: &str| {
        let mut tx = begin(&pool).await.unwrap();
        crate::grant_authority::lock_space(&mut tx, own)
            .await
            .unwrap();
        // Long enough for the other move to lock its own space, if it could.
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        let (from, to) = (format!("{own}/old.jpg"), format!("{own}/new.jpg"));
        record(&mut tx, None, &[(&from, &to)], &[]).await.unwrap();
        tx.commit().await.unwrap();
    };
    let both = async { tokio::join!(one_move("blog"), one_move("wiki")) };
    tokio::time::timeout(test_support::HANG_LIMIT, both)
        .await
        .expect("both moves must end");
    assert_eq!(covers(&pool, "blog").await[0], "wiki/new.jpg");
    assert_eq!(covers(&pool, "wiki").await[0], "blog/new.jpg");
}

#[cfg(feature = "postgres")]
#[tokio::test]
async fn a_move_can_be_claimed_while_another_is_recorded() {
    use crate::{grant_authority::GrantActor, media::uploads};
    let pool = test_support::pool().await;
    space(&pool, "blog", "public", "wiki/old.jpg", "").await;
    space(&pool, "wiki", "public", "", "").await;
    let names = ["wiki/old.jpg", "wiki/new.jpg"].map(String::from);
    let claim = uploads::acquire(&pool, &names, None, true, false, false).await;
    let claim = claim.unwrap().unwrap();
    let mut recording = claim.move_transaction().await.unwrap();
    crate::grant_authority::lock_space(&mut recording, "wiki")
        .await
        .unwrap();
    let holder = backend(&mut recording).await;
    let claiming = tokio::spawn({
        let pool = pool.clone();
        async move {
            let names = ["blog/other.jpg", "wiki/other.jpg"].map(String::from);
            let purpose = uploads::MutationPurpose::Move {
                destination: &names[1],
            };
            let actor = GrantActor::GlobalToken;
            uploads::acquire_mutation_authorized(&pool, &names, actor, purpose, false)
                .await
                .map(|_| ())
        }
    });
    test_support::wait_until_blocked_by(&pool, holder).await;
    record(&mut recording, None, &[(&names[0], &names[1])], &[])
        .await
        .unwrap();
    recording.commit().await.unwrap();
    tokio::time::timeout(test_support::HANG_LIMIT, claiming)
        .await
        .expect("the claim must end")
        .unwrap()
        .unwrap();
    assert_eq!(covers(&pool, "blog").await[0], "wiki/new.jpg");
}

/// Saving a setting of a space locks the space, then the build revision.
#[cfg(feature = "postgres")]
#[tokio::test]
async fn a_move_waits_for_a_space_before_it_changes_another() {
    let pool = test_support::pool().await;
    for slug in ["blog", "wiki"] {
        space(&pool, slug, "public", "blog/old.jpg", "").await;
    }
    let mut setting = crate::begin_write(&pool).await.unwrap();
    let holder = backend(&mut setting).await;
    crate::grant_authority::lock_space(&mut setting, "wiki")
        .await
        .unwrap();
    let moving = tokio::spawn({
        let pool = pool.clone();
        async move { move_file(&pool, None, "blog/old.jpg", "blog/new.jpg").await }
    });
    test_support::wait_until_blocked_by(&pool, holder).await;
    sqlx::query("INSERT INTO settings (key, value, updated_at) VALUES ('proof', '1', 1)")
        .execute(&mut **setting)
        .await
        .unwrap();
    setting.commit().await.unwrap();
    tokio::time::timeout(test_support::HANG_LIMIT, moving)
        .await
        .expect("the move must end")
        .unwrap();
    for slug in ["blog", "wiki"] {
        assert_eq!(covers(&pool, slug).await[0], "blog/new.jpg", "{slug}");
    }
}

/// Hold `held` in the transaction of a move, start `other`, and record the
/// move once `other` waits for it. The file is the cover of both spaces.
#[cfg(feature = "postgres")]
async fn beside_a_move<T: Send + 'static>(
    pool: &Pool,
    held: &str,
    other: impl Future<Output = T> + Send + 'static,
) -> T {
    let mut moving = begin(pool).await.unwrap();
    let holder = backend(&mut moving).await;
    crate::grant_authority::lock_space(&mut moving, held)
        .await
        .unwrap();
    let other = tokio::spawn(other);
    test_support::wait_until_blocked_by(pool, holder).await;
    record(&mut moving, None, &[("blog/old.jpg", "blog/new.jpg")], &[])
        .await
        .unwrap();
    moving.commit().await.unwrap();
    let answer = tokio::time::timeout(test_support::HANG_LIMIT, other)
        .await
        .expect("both must end")
        .unwrap();
    for slug in ["blog", "wiki"] {
        assert_eq!(covers(pool, slug).await[0], "blog/new.jpg", "{slug}");
    }
    answer
}

/// Deleting a git remote changes every space that uses it, in no fixed order.
#[cfg(feature = "postgres")]
#[tokio::test]
async fn a_move_and_the_deletion_of_a_git_remote_both_end() {
    use crate::git_remotes::{BeginOperatorWrite, begin_operator_write};
    for held in ["blog", "wiki"] {
        let pool = test_support::pool().await;
        for slug in ["blog", "wiki"] {
            space(&pool, slug, "public", "blog/old.jpg", "").await;
        }
        sqlx::query("UPDATE spaces SET git_remote = 'public'")
            .execute(&pool)
            .await
            .unwrap();
        let operator = test_support::operator(&pool).await;
        let deletion = {
            let pool = pool.clone();
            async move {
                let BeginOperatorWrite::Granted(mut write) =
                    begin_operator_write(&pool, operator.grant()).await.unwrap()
                else {
                    panic!("the operator may delete a remote");
                };
                let cleared = write.delete_and_unassign("public").await.unwrap();
                write.commit().await.unwrap();
                cleared
            }
        };
        assert_eq!(beside_a_move(&pool, held, deletion).await, 2, "{held}");
    }
}

/// An invitation that changes its space locks the old and the new one.
#[cfg(feature = "postgres")]
#[tokio::test]
async fn a_move_and_the_change_of_an_invitation_both_end() {
    use crate::{grant_authority::GrantActor, invitations};
    let pool = test_support::pool().await;
    for slug in ["blog", "wiki"] {
        space(&pool, slug, "public", "blog/old.jpg", "").await;
    }
    let invitation = invitations::CreateParams {
        token_hash: "invitation",
        email: None,
        role: "author",
        invited_by: None,
        issuer: invitations::Issuer::GlobalToken,
        ttl_secs: 3600,
        identity_type: None,
        identity_value: None,
        scope_type: "space",
        scope_value: Some("blog"),
        max_uses: 1,
        theme: None,
        message: None,
    };
    invitations::create(&pool, &invitation).await.unwrap();
    let change = {
        let pool = pool.clone();
        async move {
            let to_wiki = invitations::UpdateParams {
                role: None,
                scope_type: None,
                scope_value: Some("wiki".into()),
                max_uses: None,
                theme: None,
                message: None,
            };
            let actor = GrantActor::GlobalToken;
            invitations::update_authorized(&pool, "invitation", &to_wiki, actor).await
        }
    };
    let changed = beside_a_move(&pool, "wiki", change).await.unwrap();
    let invitations::AuthorizedUpdate::Updated(row) = changed else {
        panic!("the invitation was not changed");
    };
    assert_eq!(row.scope_value.as_deref(), Some("wiki"));
}
