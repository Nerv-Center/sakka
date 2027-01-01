//! Scan legacy schedules under the shared source gate. Only posts that need
//! source changes take the exclusive gate, where ownership and access are
//! rechecked before publication. Refused posts become drafts and keep their time.

use crate::api::ApiError;
use crate::project_lock::ordinary;
use sakka_content::content::frontmatter::{Frontmatter, parse_frontmatter};
use sakka_content::content::refused_schedules::RefusedSchedules;
use sakka_content::dates::{Rfc3339, parse_rfc3339};
use sakka_db::post_documents::PostLocation;
use sakka_db::post_schedules::{
    block_file_post, managed_locations, refused_schedules, scheduler_publishes,
};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// What one tick found among the file posts that are due.
#[derive(Debug, Default)]
pub(super) struct FilePosts {
    pub published: usize,
    /// Posts turned into drafts because their author, or who scheduled them, lost access.
    pub blocked: usize,
    /// A post that keeps its time became due after the last build read the posts.
    pub released: bool,
}

/// `built` is when the last build read the posts.
pub(super) async fn publish_due(
    project: &Path,
    pool: &sakka_db::Pool,
    now: jiff::Timestamp,
    built: Option<jiff::Timestamp>,
) -> anyhow::Result<FilePosts> {
    let publication_error = |error: ApiError| {
        anyhow::anyhow!("Scheduled source publication failed ({})", error.status())
    };
    let scan = scan_due(project, pool, now, built)
        .await
        .map_err(publication_error)?;
    apply_due(scan, pool, now, built)
        .await
        .map_err(publication_error)
}

struct Scan {
    project: PathBuf,
    content: PathBuf,
    writes: Vec<Candidate>,
    posts: FilePosts,
}

struct Candidate {
    path: PathBuf,
    location: Option<PostLocation>,
    stamp: FileStamp,
    due: Rfc3339,
    publish_at: String,
}

async fn scan_due(
    project: &Path,
    pool: &sakka_db::Pool,
    now: jiff::Timestamp,
    built: Option<jiff::Timestamp>,
) -> Result<Scan, ApiError> {
    let gate = crate::mutation_store::recovery::read(project, pool).await?;
    let locations = managed_locations(pool).await?;
    let (gate, content, candidates) = tokio::task::spawn_blocking(move || {
        let project = gate.project();
        let content = content_folder(project);
        let managed = super::ManagedPostPaths::new(project, &locations);
        let candidates: Vec<_> = walkdir::WalkDir::new(&content)
            .follow_links(false)
            .follow_root_links(false)
            .into_iter()
            .filter_entry(|entry| !entry.file_type().is_dir() || ordinary_directory(entry.path()))
            .filter_map(Result::ok)
            .filter(|entry| {
                entry.path().extension().and_then(|value| value.to_str()) == Some("typ")
            })
            .filter_map(|entry| {
                let path = entry.into_path();
                let source = read_due(&path, &managed, now, None)?;
                Some(Candidate {
                    location: post_location(&content, &path),
                    path,
                    stamp: source.stamp,
                    due: source.due,
                    publish_at: source.frontmatter.publish_at?,
                })
            })
            .collect();
        (gate, content, candidates)
    })
    .await?;
    let mut scan = Scan {
        project: gate.project().to_owned(),
        content,
        writes: Vec::new(),
        posts: FilePosts::default(),
    };
    if candidates.is_empty() {
        return Ok(scan);
    }

    // Open a read transaction only after the walk. It lets us distinguish
    // retained times from files that need mutation using the same rules as apply.
    let mut tx = pool.begin().await?;
    let refused = refused_schedules(&mut *tx).await?;
    for candidate in candidates {
        let action = publication_action(
            &mut tx,
            &refused,
            candidate.location.as_ref(),
            Some(&candidate.publish_at),
        )
        .await?;
        if action == Action::KeepTime {
            scan.posts.released |= built.is_none_or(|built| candidate.due.is_after(built));
        } else {
            scan.writes.push(candidate);
        }
    }
    tx.commit().await?;
    drop(gate);
    Ok(scan)
}

async fn apply_due(
    scan: Scan,
    pool: &sakka_db::Pool,
    now: jiff::Timestamp,
    built: Option<jiff::Timestamp>,
) -> Result<FilePosts, ApiError> {
    let Scan {
        project,
        content,
        writes,
        mut posts,
    } = scan;
    if writes.is_empty() {
        return Ok(posts);
    }
    let pool = pool.clone();
    crate::mutation_store::operation::run(
        project.clone(),
        pool.clone(),
        move |operation| async move {
            // Address ownership must not change between exclusion and application.
            let mut tx = sakka_db::content_references::begin_write(&pool).await?;
            let locations = managed_locations(&mut **tx).await?;
            let refused = refused_schedules(&mut **tx).await?;
            let managed = Arc::new(
                tokio::task::spawn_blocking(move || super::ManagedPostPaths::new(&project, &locations))
                    .await?,
            );
            let mut enlisted = false;
            for candidate in writes {
                let content = content.clone();
                let managed = managed.clone();
                let Some((candidate, source)) = tokio::task::spawn_blocking(move || {
                    let parents = candidate.path.strip_prefix(&content).ok()?.parent()?;
                    let mut directory = content;
                    if !ordinary_directory(&directory) {
                        return None;
                    }
                    for part in parents {
                        directory.push(part);
                        if !ordinary_directory(&directory) {
                            return None;
                        }
                    }
                    let source = read_due(&candidate.path, &managed, now, Some(candidate.stamp))?;
                    (source.frontmatter.publish_at.as_deref() == Some(&candidate.publish_at))
                        .then_some((candidate, source))
                })
                .await?
                else {
                    continue;
                };

                let DueSource {
                    mut frontmatter,
                    body,
                    due,
                    ..
                } = source;
                let location = candidate.location.as_ref();
                let action =
                    publication_action(&mut tx, &refused, location, frontmatter.publish_at.as_deref())
                        .await?;
                match action {
                    Action::KeepTime => {
                        posts.released |= built.is_none_or(|built| due.is_after(built));
                        continue;
                    }
                    Action::Block => {
                        tracing::warn!(
                            path = %candidate.path.display(),
                            "scheduled publication refused: the post's author, or the account that set its time, lost access before that time"
                        );
                        frontmatter.draft = true;
                    }
                    Action::Publish => frontmatter.publish_at = None,
                }
                // The row changes only once the file text exists, so a post
                // that cannot be written keeps both as they were.
                let Ok(raw) = frontmatter.serialize_with_body(&body) else {
                    continue;
                };
                if action == Action::Block && let Some(at) = location {
                    block_file_post(&mut tx, &at.space, &at.category, &at.slug).await?;
                }
                if !enlisted {
                    let receipt =
                        sakka_db::filesystem_mutations::record(&mut tx, operation.id()).await?;
                    operation.enlist(receipt).await?;
                    enlisted = true;
                }
                operation.write(&candidate.path, raw.as_bytes()).await?;
                if action == Action::Block {
                    posts.blocked += 1;
                } else {
                    posts.published += 1;
                }
            }
            if enlisted {
                operation.finish(tx.commit().await).await?;
            } else {
                tx.rollback().await?;
            }
            Ok(posts)
        },
    )
    .await
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Block,
    KeepTime,
    Publish,
}

async fn publication_action(
    tx: &mut sqlx::Transaction<'_, sakka_db::Db>,
    refused: &RefusedSchedules,
    location: Option<&PostLocation>,
    publish_at: Option<&str>,
) -> anyhow::Result<Action> {
    let Some(at) = location else {
        return Ok(Action::Publish);
    };
    if refused.refuses(at, publish_at) {
        return Ok(Action::Block);
    }
    if scheduler_publishes(tx, &at.space, &at.category, &at.slug).await? {
        Ok(Action::Publish)
    } else {
        Ok(Action::KeepTime)
    }
}

/// The address a post file at `content/<space>/<category>/<slug>.typ` is
/// indexed under, or `None` if no post row can name it.
fn post_location(content: &Path, path: &Path) -> Option<PostLocation> {
    let relative = path.strip_prefix(content).ok()?;
    let mut parts = relative.iter().map(|part| part.to_str());
    let (Some(Some(space)), Some(Some(category)), Some(Some(_)), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    Some(PostLocation {
        space: space.to_owned(),
        category: category.to_owned(),
        slug: relative.file_stem()?.to_str()?.to_owned(),
    })
}

/// The folder that holds the posts. A build reads a linked `content` folder,
/// so follow that one link here. A folder that cannot be resolved has no posts.
fn content_folder(project: &Path) -> PathBuf {
    let content = project.join("content");
    if ordinary_directory(&content) {
        return content;
    }
    content.canonicalize().unwrap_or(content)
}

fn ordinary_directory(path: &Path) -> bool {
    ordinary(path)
        .ok()
        .flatten()
        .is_some_and(|metadata| metadata.is_dir())
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    modified: Option<SystemTime>,
}

impl FileStamp {
    fn read(file: &File) -> Option<Self> {
        let metadata = file.metadata().ok()?;
        Some(Self {
            len: metadata.len(),
            modified: metadata.modified().ok(),
        })
    }
}

/// One bounded source read. The scan discards the body before moving to the next file.
struct DueSource {
    stamp: FileStamp,
    due: Rfc3339,
    frontmatter: Frontmatter,
    body: String,
}

fn read_due(
    path: &Path,
    managed: &super::ManagedPostPaths,
    now: jiff::Timestamp,
    expected: Option<FileStamp>,
) -> Option<DueSource> {
    if managed.contains_path(path)
        || !ordinary(path)
            .ok()
            .flatten()
            .is_some_and(|metadata| metadata.is_file())
    {
        return None;
    }
    // Exclude the managed identities known at the start of the shared scan
    // before reading source contents. Apply refreshes the set under the exclusive gate.
    let mut file = super::open_writable(path)?;
    if managed.contains_file(&file) {
        return None;
    }
    const LIMIT: u64 = 8 * 1024 * 1024;
    let stamp = FileStamp::read(&file)?;
    if stamp.len > LIMIT || expected.is_some_and(|expected| stamp != expected) {
        return None;
    }
    let mut raw = String::new();
    (&mut file).take(LIMIT + 1).read_to_string(&mut raw).ok()?;
    if raw.len() as u64 > LIMIT {
        return None;
    }
    let (frontmatter, body) = parse_frontmatter(&raw).ok()?;
    let due = parse_rfc3339(frontmatter.publish_at.as_deref()?).ok()?;
    if frontmatter.draft || due.is_after(now) || FileStamp::read(&file)? != stamp {
        return None;
    }
    Some(DueSource {
        stamp,
        due,
        frontmatter,
        body,
    })
}

#[cfg(test)]
mod tests {
    use sakka_db::test_support::HANG_LIMIT;

    #[tokio::test]
    async fn legacy_schedule_skips_a_source_adopted_after_the_scan() {
        use sakka_content::content::source_envelope::SourceEnvelope;
        use sakka_db::post_documents::{self, CreateDocumentRequest, SaveKind, SaveMode};

        let project = tempfile::tempdir().unwrap();
        let pool = sakka_db::test_support::pool().await;
        sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
            .execute(&pool)
            .await
            .unwrap();
        let owner = sakka_db::users::create(&pool, "owner", "fake", sakka_db::users::Role::User)
            .await
            .unwrap();
        sakka_db::permissions::set(&pool, owner, "news", "author")
            .await
            .unwrap();
        let actor = sakka_db::test_support::writer(&pool, owner).await;
        let path = project.path().join("content/news/articles/scheduled.typ");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let raw = "---\ntitle='Scheduled'\ndate='2020-01-01'\npublish_at='2020-01-01T00:00:00Z'\n---\nBody";
        std::fs::write(&path, raw).unwrap();
        let now = "2026-01-01T00:00:00Z".parse().unwrap();
        let scan = tokio::time::timeout(
            HANG_LIMIT,
            super::scan_due(project.path(), &pool, now, None),
        )
        .await
        .expect("the scheduler did not finish its scan")
        .unwrap();
        assert_eq!(scan.writes.len(), 1);
        post_documents::create_document(
            &pool,
            actor.grant(),
            CreateDocumentRequest {
                mode: SaveMode {
                    kind: SaveKind::Explicit,
                    edit_session: None,
                    schedule_version: None,
                },
                space: "news".into(),
                category: "articles".into(),
                slug: Some("scheduled".into()),
                title_slug: None,
                document: SourceEnvelope::parse(raw.into()).unwrap().draft(),
                request_id: uuid::Uuid::new_v4().to_string(),
                draft_session_id: uuid::Uuid::new_v4().to_string(),
            },
        )
        .await
        .unwrap();

        let posts = tokio::time::timeout(HANG_LIMIT, super::apply_due(scan, &pool, now, None))
            .await
            .expect("the scheduler did not finish applying its scan")
            .unwrap();
        assert_eq!(posts.published, 0);
        assert_eq!(posts.blocked, 0);
        assert_eq!(std::fs::read_to_string(path).unwrap(), raw);
        sakka_db::test_support::cleanup(pool).await;
    }

    #[tokio::test]
    async fn legacy_schedule_retries_a_source_edited_after_the_scan() {
        let project = tempfile::tempdir().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let path = project.path().join("content/news/general/scheduled.typ");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let raw =
            "---\ntitle='Scheduled'\ndate='2020-01-01'\npublish_at='2020-01-01T00:00:00Z'\n---\n";
        std::fs::write(&path, format!("{raw}Original body")).unwrap();
        let now = "2026-01-01T00:00:00Z".parse().unwrap();
        let scan = tokio::time::timeout(
            HANG_LIMIT,
            super::scan_due(project.path(), &pool, now, None),
        )
        .await
        .expect("the scheduler did not finish its scan")
        .unwrap();
        assert_eq!(scan.writes.len(), 1);
        let updated_body = "A longer body edited after the scan";
        let updated = format!("{raw}{updated_body}");
        std::fs::write(&path, &updated).unwrap();

        let stale = tokio::time::timeout(HANG_LIMIT, super::apply_due(scan, &pool, now, None))
            .await
            .expect("the scheduler did not finish applying its scan")
            .unwrap();
        assert_eq!(stale.published, 0);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), updated);

        let next = tokio::time::timeout(
            HANG_LIMIT,
            super::publish_due(project.path(), &pool, now, None),
        )
        .await
        .expect("the next scheduler tick did not finish")
        .unwrap();
        assert_eq!(next.published, 1);
        let written = std::fs::read_to_string(&path).unwrap();
        let (frontmatter, body) = super::parse_frontmatter(&written).unwrap();
        assert_eq!(frontmatter.publish_at, None);
        assert_eq!(body, updated_body);
        sakka_db::test_support::cleanup(pool).await;
    }

    #[tokio::test]
    async fn legacy_schedule_idle_scan_completes_during_a_build() {
        let project = tempfile::tempdir().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let author = sakka_db::users::create(&pool, "owner", "fake", sakka_db::users::Role::User)
            .await
            .unwrap();
        sqlx::query("INSERT INTO spaces(slug,name,space_type) VALUES('docs','Docs','wiki')")
            .execute(&pool)
            .await
            .unwrap();
        let past = "2020-01-01T00:00:00Z";
        sqlx::query(sakka_db::sq(
            "INSERT INTO posts(space,category,slug,title,date,file_mtime,author_id,publish_at) \
             VALUES('docs','general','page','Page','2020-01-01',0,$1,$2)",
        ))
        .bind(author)
        .bind(past)
        .execute(&pool)
        .await
        .unwrap();
        let content = project.path().join("content/docs/general");
        std::fs::create_dir_all(&content).unwrap();
        let mut sources = Vec::new();
        for (slug, publish_at, draft) in [
            ("page", past, false),
            ("draft", past, true),
            ("future", "2099-01-01T00:00:00Z", false),
        ] {
            let path = content.join(format!("{slug}.typ"));
            let raw = format!(
                "---\ntitle='Post'\ndate='2020-01-01'\npublish_at='{publish_at}'\ndraft={draft}\n---\nBody"
            );
            std::fs::write(&path, &raw).unwrap();
            sources.push((path, raw));
        }
        // Hold the same shared source gate as a build through the entire tick.
        let build = crate::mutation_store::recovery::read(project.path(), &pool)
            .await
            .unwrap();
        let now = "2026-01-01T00:00:00Z".parse().unwrap();
        let already_shown = "2020-01-02T00:00:00Z".parse().unwrap();
        let result = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            let shown = super::publish_due(project.path(), &pool, now, Some(already_shown)).await?;
            let unseen = super::publish_due(project.path(), &pool, now, None).await?;
            Ok::<_, anyhow::Error>([shown, unseen])
        })
        .await;
        drop(build);
        let [shown, unseen] = result.expect("the idle scan waited for the build").unwrap();
        assert!(!shown.released);
        assert!(unseen.released);
        for posts in [shown, unseen] {
            assert_eq!(posts.published, 0);
            assert_eq!(posts.blocked, 0);
        }
        for (path, raw) in sources {
            assert_eq!(std::fs::read_to_string(path).unwrap(), raw);
        }
        sakka_db::test_support::cleanup(pool).await;
    }

    /// The due posts of a project whose `content` folder is a link to `target`.
    #[cfg(unix)]
    async fn scan_linked_content(
        project: &std::path::Path,
        target: &std::path::Path,
        pool: &sakka_db::Pool,
    ) -> super::Scan {
        const DUE: &str = "---\ntitle='Scheduled'\ndate='2020-01-01'\npublish_at='2020-01-01T00:00:00Z'\n---\nBody";
        let general = target.join("news/general");
        std::fs::create_dir_all(&general).unwrap();
        std::fs::write(general.join("scheduled.typ"), DUE).unwrap();
        std::os::unix::fs::symlink(target, project.join("content")).unwrap();
        // A link inside the folder leads to a post that is not the project's.
        let elsewhere = project.join("elsewhere/general");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("other.typ"), DUE).unwrap();
        std::os::unix::fs::symlink(project.join("elsewhere"), target.join("linked")).unwrap();
        let now = "2026-01-01T00:00:00Z".parse().unwrap();
        tokio::time::timeout(HANG_LIMIT, super::scan_due(project, pool, now, None))
            .await
            .expect("the scheduler did not finish its scan")
            .unwrap()
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn legacy_schedule_scans_a_linked_content_folder() {
        let project = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let scan = scan_linked_content(project.path(), target.path(), &pool).await;
        let found: Vec<_> = scan
            .writes
            .iter()
            .map(|post| post.location.as_ref().unwrap().slug.as_str())
            .collect();
        assert_eq!(found, ["scheduled"]);
        sakka_db::test_support::cleanup(pool).await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn legacy_schedule_publishes_through_a_link_inside_the_project() {
        let project = tempfile::tempdir().unwrap();
        let target = project.path().join("sources");
        let pool = sakka_db::test_support::pool().await;
        let scan = scan_linked_content(project.path(), &target, &pool).await;
        let now = "2026-01-01T00:00:00Z".parse().unwrap();
        let posts = tokio::time::timeout(HANG_LIMIT, super::apply_due(scan, &pool, now, None))
            .await
            .expect("the scheduler did not finish applying its scan")
            .unwrap();
        assert_eq!(posts.published, 1);
        let written = std::fs::read_to_string(target.join("news/general/scheduled.typ")).unwrap();
        assert!(!written.contains("publish_at"), "{written}");
        sakka_db::test_support::cleanup(pool).await;
    }

    #[tokio::test]
    async fn legacy_schedule_commit_failure_restores_its_source() {
        let project = tempfile::tempdir().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let source = project.path().join("content/news/general/scheduled.typ");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        let raw = "---\ntitle='Scheduled'\ndate='2026-01-01'\npublish_at='2020-01-01T00:00:00Z'\n---\nBody";
        std::fs::write(&source, raw).unwrap();
        crate::mutation_store::test_support::fail_file_commits(&pool).await;
        let result =
            super::publish_due(project.path(), &pool, sakka_content::dates::now(), None).await;
        assert!(
            result.is_err(),
            "legacy scheduler bypassed the filesystem receipt transaction"
        );
        assert_eq!(std::fs::read_to_string(source).unwrap(), raw);
    }
}
