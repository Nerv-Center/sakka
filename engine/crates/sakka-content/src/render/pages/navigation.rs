//! Shared space navigation context for Portal, supporting pages and articles.
use super::*;

pub(super) fn insert(
    ctx: &mut Context,
    engine: &TemplateEngine,
    graph: &ContentGraph,
    space: SpaceId,
    theme: &str,
    current: &str,
) -> Result<()> {
    let slug = &graph.space(space).slug;
    let Some(snapshot) = graph.navigation_for(slug) else {
        return Ok(());
    };
    let owner = graph
        .owner_key(slug)
        .ok_or_else(|| anyhow::anyhow!("Navigation owner is unavailable"))?;
    let slots = engine.menu_slots(theme)?;
    snapshot.draft.validate_slots(slots)?;
    let mut menus = graph
        .published_destinations()
        .menus(&snapshot.draft, owner, current)?;
    for slot in slots {
        menus.entry(slot.id.clone()).or_default();
    }
    menus.entry("header".into()).or_default();
    menus.entry("footer".into()).or_default();
    let home = graph.published_destinations().resolve(
        &crate::navigation::Destination::Portal {
            scope: crate::navigation::SpaceSelector::ThisSpace {},
        },
        Some(owner),
        None,
    )?;
    ctx.insert("navigation", &menus);
    ctx.insert("navigation_enabled", &true);
    ctx.insert("owner_home_url", &home);
    // A published menu replaces automatic directory links on this owner's routes.
    for name in ["nav_blogs", "nav_wikis", "nav_notes"] {
        ctx.insert(name, &Vec::<SpaceNav>::new());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navigation::{
        ContentKey, Destination, NavigationDraft, NavigationItem, NavigationSnapshot,
        SpaceSelector,
        identity::{ContentKind, OwnedSnapshots, ReferenceAddress},
    };
    #[test]
    fn published_owner_menu_is_shared_by_home_archive_and_article() {
        let mut graph = crate::content::graph::build_test_graph();
        let space = graph
            .spaces()
            .into_iter()
            .find(|(_, s)| s.config.space_type == "blog")
            .unwrap()
            .0;
        let slug = graph.space(space).slug.clone();
        let owner = ContentKey::new();
        let snapshot = NavigationSnapshot {
            space: slug.clone(),
            revision: 1,
            draft: NavigationDraft {
                menus: [(
                    "header".into(),
                    vec![NavigationItem {
                        id: "home".into(),
                        label: "<Owner home>".into(),
                        target: Destination::Portal {
                            scope: SpaceSelector::ThisSpace {},
                        },
                        section_id: None,
                        new_tab: true,
                        icon: Some("home".into()),
                    }],
                )]
                .into(),
                ..Default::default()
            },
        };
        graph
            .set_owned_snapshots(OwnedSnapshots {
                portals: vec![],
                pages: vec![],
                navigation: vec![snapshot],
                references: vec![ReferenceAddress {
                    key: owner,
                    kind: ContentKind::Space,
                    owner_key: None,
                    category: "".into(),
                    slug: slug.clone(),
                }],
            })
            .unwrap();
        let themes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scaffold/themes");
        let engine = TemplateEngine::load(&themes, &["vanilla-base"]).unwrap();
        let category = graph.categories_of(space)[0].0;
        let post = graph.contents_of(category)[0].0;
        for html in [
            render_space_index(&engine, &graph, &themes, space).unwrap(),
            render_category_index(&engine, &graph, space, category, 1, 10).unwrap(),
            render_post_page(&engine, &graph, post).unwrap(),
        ] {
            assert!(html.contains("&lt;Owner home&gt;"));
            assert!(html.contains("class=\"nav-link-icon\""));
            assert!(html.contains("target=\"_blank\" rel=\"noopener noreferrer\""));
            assert!(html.contains(&format!(
                "href=\"{}/blogs/{slug}/\" class=\"site-title",
                graph.config().base_url
            )));
            assert!(!html.contains("<span class=\"nav-type\">wiki</span>"));
        }
        let mut invalid = graph.owned_navigation()[0].clone();
        invalid.draft.menus.insert("removed-slot".into(), vec![]);
        let references = graph.reference_addresses().to_vec();
        graph
            .set_owned_snapshots(OwnedSnapshots {
                portals: vec![],
                pages: vec![],
                navigation: vec![invalid],
                references,
            })
            .unwrap();
        assert!(render_space_index(&engine, &graph, &themes, space).is_err());
    }
}
