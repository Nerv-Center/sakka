//! Captured schedule ticks and metadata-only protection for legacy file publication.
use crate::builder::BuildQueue;
use chrono::{DateTime, Utc};
use sakka_db as db;
use std::{
    collections::BTreeSet,
    fs::File,
    path::{Path, PathBuf},
    sync::Arc,
};
#[derive(Default)]
pub(crate) struct ManagedPostPaths {
    logical: BTreeSet<PathBuf>,
    canonical: BTreeSet<PathBuf>,
    identities: BTreeSet<(u64, u64)>,
    unavailable_identity: bool,
}
fn path_key(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from(path.to_string_lossy().replace('/', "\\").to_lowercase())
    }
    #[cfg(not(windows))]
    {
        path.to_owned()
    }
}
fn file_identity(file: &File) -> Option<(u64, u64)> {
    #[cfg(windows)]
    {
        let info = winapi_util::file::information(file).ok()?;
        Some((info.volume_serial_number(), info.file_index()))
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = file.metadata().ok()?;
        Some((meta.dev(), meta.ino()))
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = file;
        None
    }
}
impl ManagedPostPaths {
    fn new(project: &Path, locations: &[db::post_documents::PostLocation]) -> Self {
        let mut paths = Self::default();
        for location in locations {
            let path = project
                .join("content")
                .join(&location.space)
                .join(&location.category)
                .join(format!("{}.typ", location.slug));
            paths.logical.insert(path_key(&path));
            if let Ok(canonical) = path.canonicalize() {
                paths.canonical.insert(path_key(&canonical));
            }
            match File::open(&path) {
                Ok(file) => {
                    if let Some(identity) = file_identity(&file) {
                        paths.identities.insert(identity);
                    } else {
                        paths.unavailable_identity = true;
                        tracing::warn!(path=%path.display(),"Managed source identity unavailable; legacy schedule writes skipped");
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    paths.unavailable_identity = true;
                    tracing::warn!(path=%path.display(),%error,"Managed source identity unavailable; legacy schedule writes skipped");
                }
            }
        }
        paths
    }
    pub(crate) fn contains_path(&self, path: &Path) -> bool {
        self.unavailable_identity
            || self.logical.contains(&path_key(path))
            || path
                .canonicalize()
                .ok()
                .is_some_and(|path| self.canonical.contains(&path_key(&path)))
    }
    pub(crate) fn contains_file(&self, file: &File) -> bool {
        if self.logical.is_empty() {
            return false;
        }
        match file_identity(file) {
            Some(identity) => self.identities.contains(&identity),
            None => {
                tracing::warn!("Source identity unavailable; legacy schedule write skipped");
                true
            }
        }
    }
}
#[derive(Debug, Default, PartialEq, Eq)]
struct DuePosts {
    admitted: usize,
    legacy_changed: usize,
}
impl DuePosts {
    fn needs_build(&self) -> bool {
        self.admitted > 0 || self.legacy_changed > 0
    }
}
async fn collect_due(
    project: &Path,
    pool: &db::Pool,
    now: DateTime<Utc>,
) -> anyhow::Result<DuePosts> {
    let locations = db::post_schedules::managed_locations(pool).await?;
    let admitted = db::post_schedules::dispatch_due_posts(pool, now).await?;
    let project = project.to_owned();
    let legacy_changed = tokio::task::spawn_blocking(move || {
        let paths = ManagedPostPaths::new(&project, &locations);
        crate::watcher::clear_due_publish_at(&project, &paths, now).unwrap_or(0)
    })
    .await?;
    Ok(DuePosts {
        admitted,
        legacy_changed,
    })
}
/// One background tick; private saves and empty ticks never request a build.
pub(crate) async fn run_tick(
    project: &Path,
    pool: &db::Pool,
    queue: &Arc<BuildQueue>,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    let due = collect_due(project, pool, now).await?;
    if due.legacy_changed > 0 {
        sakka_git::try_commit_async(
            project.to_owned(),
            format!("Publish {} scheduled post(s)", due.legacy_changed),
        )
        .await;
    }
    if due.needs_build() {
        queue.build().await?;
        if due.legacy_changed > 0 {
            db::posts::sync_from_dir(pool, &project.join("content")).await?;
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use db::post_documents::{self, CreateDocumentRequest};
    use sakka_content::content::source_envelope::SourceEnvelope;
    const RAW: &str = "---\r\ntitle = \"Scheduled\" # keep\r\ndate = \"2026-10-27\"\r\npublish_at = \"2020-01-01T00:00:00Z\"\r\ncustom = 7\r\n---\r\nBody\r\n";
    #[tokio::test]
    async fn post_schedules_refused_schedule_still_runs_legacy_publication() {
        use sha2::{Digest, Sha256};
        let p = db::test_support::pool().await;
        sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
            .execute(&p)
            .await
            .unwrap();
        let actor = db::test_support::writer(
            &p,
            db::users::create(&p, "owner", "fake", db::users::Role::User)
                .await
                .unwrap(),
        )
        .await;
        db::permissions::set(&p, actor.user_id, "news", "author")
            .await
            .unwrap();
        let managed = post_documents::create_document(
            &p,
            actor.grant(),
            CreateDocumentRequest {
                space: "news".into(),
                category: "articles".into(),
                slug: "managed".into(),
                document: SourceEnvelope::parse(RAW.into()).unwrap().draft(),
                request_id: uuid::Uuid::new_v4().to_string(),
                draft_session_id: uuid::Uuid::new_v4().to_string(),
            },
        )
        .await
        .unwrap();
        let unreadable = "no header";
        let checksum: String = Sha256::digest(unreadable.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        sqlx::query(db::sq("INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) VALUES($1,2,'news','articles','managed',$2,$3,$4,0)"))
            .bind(&managed.post_id)
            .bind(unreadable)
            .bind(checksum)
            .bind(actor.user_id)
            .execute(&p)
            .await
            .unwrap();
        db::post_schedules::schedule_post(
            &p,
            actor.grant(),
            &managed.post_id,
            db::post_schedules::ScheduleRequest {
                expected_revision: "2".into(),
                expected_schedule_version: None,
                due_at: "2020-01-01T00:00:00Z".into(),
                request_id: uuid::Uuid::new_v4().to_string(),
            },
        )
        .await
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let content = dir.path().join("content/news/articles");
        std::fs::create_dir_all(&content).unwrap();
        let legacy = content.join("legacy.typ");
        std::fs::write(&legacy, RAW).unwrap();
        let due = collect_due(dir.path(), &p, Utc::now()).await.unwrap();
        assert_eq!(
            due,
            DuePosts {
                admitted: 0,
                legacy_changed: 1
            }
        );
        assert!(
            !std::fs::read_to_string(&legacy)
                .unwrap()
                .contains("publish_at")
        );
        db::test_support::cleanup(p).await;
    }
    #[tokio::test]
    async fn post_schedules_legacy_tick_preserves_managed_case_and_hardlink_aliases() {
        let p = db::test_support::pool().await;
        sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
            .execute(&p)
            .await
            .unwrap();
        let actor = sakka_db::test_support::writer(
            &p,
            db::users::create(&p, "owner", "fake", db::users::Role::User)
                .await
                .unwrap(),
        )
        .await;
        db::permissions::set(&p, actor.user_id, "news", "author")
            .await
            .unwrap();
        post_documents::create_document(
            &p,
            actor.grant(),
            CreateDocumentRequest {
                space: "news".into(),
                category: "articles".into(),
                slug: "managed".into(),
                document: SourceEnvelope::parse(RAW.into()).unwrap().draft(),
                request_id: uuid::Uuid::new_v4().to_string(),
                draft_session_id: uuid::Uuid::new_v4().to_string(),
            },
        )
        .await
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let content = dir.path().join("content/news/articles");
        std::fs::create_dir_all(&content).unwrap();
        #[cfg(windows)]
        let managed = content.join("MaNaGeD.typ");
        #[cfg(not(windows))]
        let managed = content.join("managed.typ");
        std::fs::write(&managed, RAW).unwrap();
        let alias = content.join("alias.typ");
        std::fs::hard_link(&managed, &alias).unwrap();
        let legacy = content.join("legacy.typ");
        std::fs::write(&legacy, RAW).unwrap();
        let due = collect_due(dir.path(), &p, Utc::now()).await.unwrap();
        assert_eq!(std::fs::read_to_string(&managed).unwrap(), RAW);
        assert_eq!(std::fs::read_to_string(&alias).unwrap(), RAW);
        assert_eq!(
            due,
            DuePosts {
                admitted: 0,
                legacy_changed: 1
            }
        );
        let raw = std::fs::read_to_string(&legacy).unwrap();
        let (fm, _) = sakka_content::content::frontmatter::parse_frontmatter(&raw).unwrap();
        assert_eq!(fm.publish_at, None);
        assert_eq!(
            collect_due(dir.path(), &p, Utc::now()).await.unwrap(),
            DuePosts::default()
        );
        db::test_support::cleanup(p).await;
    }
    #[tokio::test]
    async fn post_schedules_empty_ticks_do_not_request_builds() {
        let pool = db::test_support::pool().await;
        let dir = tempfile::tempdir().unwrap();
        let queue = BuildQueue::new(
            dir.path().to_owned(),
            dir.path().join("output"),
            pool.clone(),
        );
        run_tick(dir.path(), &pool, &queue, Utc::now())
            .await
            .unwrap();
        run_tick(dir.path(), &pool, &queue, Utc::now())
            .await
            .unwrap();
        assert_eq!(queue.requested(), 0);
        assert!(!dir.path().join("output").exists());
        db::test_support::cleanup(pool).await;
    }
}
