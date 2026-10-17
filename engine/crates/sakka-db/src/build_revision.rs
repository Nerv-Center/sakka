//! Public-content revision guards for generation activation. Private section
//! drafts do not invalidate an accepted build; committed public changes do.
use crate::{Db, Pool, content_references};

pub async fn read(pool: &Pool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT revision FROM public_build_state WHERE id=1")
        .fetch_one(pool)
        .await
}

pub async fn guard(pool: &Pool, expected: i64) -> anyhow::Result<sqlx::Transaction<'_, Db>> {
    let mut tx = content_references::begin_write(pool).await?;
    let actual:Option<i64>=sqlx::query_scalar(crate::sq("UPDATE public_build_state SET revision=revision WHERE id=1 AND revision=$1 RETURNING revision"))
        .bind(expected).fetch_optional(&mut *tx).await?;
    anyhow::ensure!(
        actual == Some(expected),
        "Public content changed during this build. Rebuild to publish the current content."
    );
    Ok(tx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{cleanup, pool, seed};
    #[tokio::test]
    async fn public_edits_reject_stale_activation_but_private_drafts_do_not() {
        let pool = pool().await;
        seed(&pool).await;
        let before = read(&pool).await.unwrap();
        let draft = sakka_content::space_page::SpacePageDraft::blank("Cast", "cast");
        let page = crate::space_pages::create(&pool, "game", &draft)
            .await
            .unwrap();
        crate::space_pages::save_state(&pool, "game", page.key.as_str(), &draft, 1)
            .await
            .unwrap();
        crate::space_portals::save_state(
            &pool,
            "game",
            &sakka_content::space_portal::SpacePortalDraft {
                document: Default::default(),
            },
            0,
        )
        .await
        .unwrap();
        crate::space_navigation::save_state(&pool, "game", &Default::default(), 0)
            .await
            .unwrap();
        let global = sakka_content::page_document::PageDraft {
            title: "Draft".into(),
            document: Default::default(),
            in_nav: false,
            nav_order: 0,
        };
        crate::page_drafts::create(&pool, "draft", &global, "blank-sections")
            .await
            .unwrap();
        crate::page_drafts::save_state(&pool, "draft", &global, 0)
            .await
            .unwrap();
        assert_eq!(read(&pool).await.unwrap(), before);
        guard(&pool, before)
            .await
            .unwrap()
            .rollback()
            .await
            .unwrap();
        sqlx::query("UPDATE spaces SET name='Changed' WHERE slug='game'")
            .execute(&pool)
            .await
            .unwrap();
        assert!(guard(&pool, before).await.is_err());
        let current = read(&pool).await.unwrap();
        sqlx::query("UPDATE space_pages SET published_json=draft_json,published_revision=revision")
            .execute(&pool)
            .await
            .unwrap();
        assert!(read(&pool).await.unwrap() > current);
        cleanup(pool).await;
    }
}
