use super::*;
use sakka_db::users::Role;

#[tokio::test]
async fn local_assignment_rejects_a_non_admin_without_changing_its_role() {
    let pool = sakka_db::test_support::pool().await;
    let user = sakka_db::users::create(&pool, "member", "test-hash", Role::User)
        .await
        .unwrap();
    let result = apply(
        &pool,
        OperatorAction::Grant {
            username: "member".into(),
        },
    )
    .await;
    assert!(result.is_err());
    assert!(!sakka_db::operators::has(&pool, user).await.unwrap());
    assert_eq!(
        sakka_db::users::find_by_id(&pool, user)
            .await
            .unwrap()
            .unwrap()
            .role,
        "user"
    );
}

#[tokio::test]
async fn local_assignment_lists_and_revokes_the_named_account() {
    let pool = sakka_db::test_support::pool().await;
    let user = sakka_db::users::create(&pool, "owner", "test-hash", Role::Admin)
        .await
        .unwrap();
    apply(
        &pool,
        OperatorAction::Grant {
            username: "owner".into(),
        },
    )
    .await
    .unwrap();
    assert!(sakka_db::operators::has(&pool, user).await.unwrap());
    let listing = apply(&pool, OperatorAction::List).await.unwrap();
    assert!(listing.contains("owner"));
    assert!(!listing.contains("test-hash"));
    apply(
        &pool,
        OperatorAction::Revoke {
            username: "owner".into(),
        },
    )
    .await
    .unwrap();
    assert!(!sakka_db::operators::has(&pool, user).await.unwrap());
    assert_eq!(
        apply(&pool, OperatorAction::List).await.unwrap(),
        "No operators assigned."
    );
}

#[tokio::test]
async fn local_assignment_requires_an_existing_account() {
    let pool = sakka_db::test_support::pool().await;
    for action in [
        OperatorAction::Grant {
            username: "missing".into(),
        },
        OperatorAction::Revoke {
            username: "missing".into(),
        },
    ] {
        assert!(apply(&pool, action).await.is_err());
    }
}
