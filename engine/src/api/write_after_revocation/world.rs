//! One seeded instance per run: accounts with sessions, a private and a public
//! space, and a category and post in each, on a temporary project directory.

use crate::api::rbac_http_test::{
    create_test_user, grant_space_role, make_state, seed_post_with_file, seed_space,
};
use crate::serve::AppState;
use axum::Router;
use sakka_db::users::Role;
use std::sync::Arc;
use tempfile::TempDir;

/// The password `create_test_user` gives every account.
pub(super) const PASSWORD: &str = "test-password-xyz";
pub(super) const PRIVATE_SPACE: &str = "waw-private";
pub(super) const PUBLIC_SPACE: &str = "waw-public";
pub(super) const CATEGORY: &str = "general";
pub(super) const PRIVATE_POST: &str = "private-post";
pub(super) const PUBLIC_POST: &str = "public-post";

/// A seeded account a fixture can send requests as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Actor {
    /// Site admin that sends the requests under test.
    Admin,
    /// Second site admin that performs revocations. Space-admin of both spaces.
    Revoker,
    /// Site admin with an operator assignment.
    Operator,
    /// Plain user who is space-admin of both spaces.
    SpaceAdmin,
    /// Plain user with the `author` role in both spaces. Author of both posts.
    Writer,
    /// Plain user that account-management fixtures act on.
    Target,
}

impl Actor {
    pub(super) const ALL: [Actor; 6] = [
        Actor::Admin,
        Actor::Revoker,
        Actor::Operator,
        Actor::SpaceAdmin,
        Actor::Writer,
        Actor::Target,
    ];

    pub(super) fn username(self) -> &'static str {
        match self {
            Actor::Admin => "waw-admin",
            Actor::Revoker => "waw-revoker",
            Actor::Operator => "waw-operator",
            Actor::SpaceAdmin => "waw-space-admin",
            Actor::Writer => "waw-writer",
            Actor::Target => "waw-target",
        }
    }

    fn role(self) -> Role {
        match self {
            Actor::Admin | Actor::Revoker | Actor::Operator => Role::Admin,
            Actor::SpaceAdmin | Actor::Writer | Actor::Target => Role::User,
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Account {
    pub(super) id: i64,
    pub(super) session: String,
}

pub(super) struct World {
    _directory: TempDir,
    pub(super) state: Arc<AppState>,
    pub(super) app: Router,
    accounts: Vec<(Actor, Account)>,
}

impl World {
    pub(super) async fn build() -> Self {
        let directory = TempDir::new().expect("project directory");
        let project = directory.path();
        let state = make_state(project).await;
        let mut accounts = Vec::new();
        for actor in Actor::ALL {
            let (id, session) = create_test_user(&state.pool, actor.username(), actor.role()).await;
            accounts.push((actor, Account { id, session }));
        }
        let world_id = |actor: Actor| {
            accounts
                .iter()
                .find(|(candidate, _)| *candidate == actor)
                .map(|(_, account)| account.id)
                .expect("seeded account")
        };
        sakka_db::operators::grant(&state.pool, world_id(Actor::Operator))
            .await
            .expect("operator grant");
        for (space, visibility, post) in [
            (PRIVATE_SPACE, "private", PRIVATE_POST),
            (PUBLIC_SPACE, "public", PUBLIC_POST),
        ] {
            seed_space(&state.pool, project, space, visibility).await;
            grant_space_role(&state.pool, world_id(Actor::Revoker), space, "space-admin").await;
            grant_space_role(
                &state.pool,
                world_id(Actor::SpaceAdmin),
                space,
                "space-admin",
            )
            .await;
            grant_space_role(&state.pool, world_id(Actor::Writer), space, "author").await;
            seed_post_with_file(
                &state.pool,
                project,
                space,
                CATEGORY,
                post,
                world_id(Actor::Writer),
                false,
                "public",
            )
            .await;
        }
        let app = crate::api::router(state.clone());
        Self {
            _directory: directory,
            state,
            app,
            accounts,
        }
    }

    pub(super) fn account(&self, actor: Actor) -> &Account {
        self.accounts
            .iter()
            .find(|(candidate, _)| *candidate == actor)
            .map(|(_, account)| account)
            .expect("seeded account")
    }
}
