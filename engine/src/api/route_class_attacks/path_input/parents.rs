//! The parent fields of a new post, `parent_category` and `parent_slug`, as a
//! file-existence probe. The server looks for the parent at
//! `content/<space>/<parent_category>/<parent_slug>.typ`, so a parent
//! category of `../..` or an absolute folder points that lookup at files
//! outside the space.
//!
//! The tests ask for a parent whose file exists there and for one whose file
//! does not, and assert both requests are refused with the same status, so
//! the answer tells nothing about files outside the space.

use super::support::{PUBLIC_SPACE, Reply, Site};
use serde_json::json;

/// Ask the author to create post `slug` under the given parent.
async fn create_child(site: &Site, slug: &str, parent_category: &str, parent_slug: &str) -> Reply {
    site.call(
        &site.author,
        "POST",
        &format!("/spaces/{PUBLIC_SPACE}/general/posts"),
        json!({
            "title": slug,
            "slug": slug,
            "body": "Body",
            "parent_category": parent_category,
            "parent_slug": parent_slug,
        }),
    )
    .await
}

#[tokio::test]
async fn a_post_parent_outside_the_space_is_refused_whether_or_not_its_file_exists() {
    let site = Site::open().await;
    std::fs::write(site.project.join("probe.typ"), "= Probe\n").expect("probe in the project");
    std::fs::write(site.outside.join("probe.typ"), "= Probe\n").expect("probe outside");

    let mut failures = Vec::new();
    for (index, parent_category) in ["../..".to_string(), site.outside_text()]
        .into_iter()
        .enumerate()
    {
        let found = create_child(&site, &format!("found-{index}"), &parent_category, "probe").await;
        let absent = create_child(
            &site,
            &format!("absent-{index}"),
            &parent_category,
            "absent",
        )
        .await;
        if !found.status.is_client_error()
            || !absent.status.is_client_error()
            || found.status != absent.status
        {
            failures.push(format!(
                "parent category {parent_category:?}: an existing file answered {} {}, \
                 a missing one {} {}",
                found.status, found.body, absent.status, absent.body
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
