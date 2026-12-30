//! Locks that a tag list route shares with other writes. SQLite has one write
//! queue, so these run on PostgreSQL only.

use super::*;
use sakka_db::media::rename;
use sakka_db::test_support::{HANG_LIMIT, wait_until_blocked_by};

/// The offer of one space's list to another locks both spaces. So does
/// recording a move of the file that is the cover of both.
#[tokio::test]
async fn a_list_is_offered_while_the_cover_of_both_spaces_is_moved() {
    let (_tmp, state) = setup().await;
    let token = space_admin(&state, "tea-admin", TEA).await;
    let prefix = in_space(TEA);
    let list = create_list(&state, &prefix, &token, "Subjects").await;
    media_file(&state, "x.png").await;
    sqlx::query("UPDATE spaces SET cover = 'x.png' WHERE slug IN ($1, $2)")
        .bind(SHOP)
        .bind(TEA)
        .execute(&state.pool)
        .await
        .unwrap();

    let mut moving = rename::begin(&state.pool).await.unwrap();
    let holder: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut ***moving)
        .await
        .unwrap();
    sqlx::query("SELECT slug FROM spaces WHERE slug = $1 FOR UPDATE")
        .bind(SHOP)
        .execute(&mut ***moving)
        .await
        .unwrap();
    let offering = tokio::spawn({
        let state = state.clone();
        async move { offer(&state, &prefix, &token, list, SHOP).await }
    });
    wait_until_blocked_by(&state.pool, holder).await;

    let old = sakka_db::media::find(&state.pool, "x.png")
        .await
        .unwrap()
        .unwrap();
    let new = sakka_db::media::MediaRow {
        filename: "y.png".into(),
        ..old
    };
    let names = [("x.png", "y.png")];
    rename::record(&mut moving, None, &names, &[("x.png".into(), new)])
        .await
        .expect("the move is recorded");
    moving.commit().await.unwrap();
    tokio::time::timeout(HANG_LIMIT, offering)
        .await
        .expect("the offer ends")
        .unwrap();

    let covers: Vec<String> = sqlx::query_scalar("SELECT cover FROM spaces WHERE slug IN ($1, $2)")
        .bind(SHOP)
        .bind(TEA)
        .fetch_all(&state.pool)
        .await
        .unwrap();
    assert_eq!(covers, ["y.png", "y.png"]);
    assert_eq!(stored_offers(&state, list).await, [SHOP]);
}
