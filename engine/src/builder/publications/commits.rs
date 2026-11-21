//! Commit succeeded post publication files to their space's Git mirror.
//! Commit failures never fail the publication.
use sakka_db::publications::{PostAction, SucceededPost};

pub(in crate::builder) async fn commit_succeeded(
    commits: Option<&sakka_git::CommitQueue>,
    pool: &sakka_db::Pool,
    posts: &[SucceededPost],
) {
    let Some(commits) = commits else { return };
    for post in posts {
        let codename = match sakka_db::spaces::get(pool, &post.location.space).await {
            Ok(Some(space)) => match space.git_remote {
                Some(codename) => codename,
                None => continue,
            },
            Ok(None) => continue,
            Err(error) => {
                tracing::warn!(post = %post.post_id, "Could not read the space for a publication commit: {error:#}");
                continue;
            }
        };
        let location = &post.location;
        let address = format!("{}/{}/{}", location.space, location.category, location.slug);
        let mut files = vec![format!("content/{address}.typ")];
        if let Some(previous) = &post.previous_location {
            files.push(format!(
                "content/{}/{}/{}.typ",
                previous.space, previous.category, previous.slug
            ));
        }
        let verb = match post.action {
            PostAction::Publish => "Publish",
            PostAction::Unpublish => "Unpublish",
            PostAction::Remove => "Delete",
        };
        let mut message = format!("{verb} {address}");
        if !post.title.trim().is_empty() {
            message.push_str(": ");
            message.push_str(&post.title);
        }
        if let Some(note) = post
            .note
            .as_deref()
            .map(str::trim)
            .filter(|note| !note.is_empty())
        {
            message.push_str("\n\n");
            message.push_str(note);
        }
        commits.commit_to_codename(codename, files, message).await;
    }
}
