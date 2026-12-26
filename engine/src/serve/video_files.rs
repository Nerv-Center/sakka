//! The files in a `.variants` folder that `/media` serves: a video's
//! thumbnail and its finished automatic encodes, which built pages link.
//! This module only names them. Whoever may read the video may read them, so
//! the caller decides access by [`VideoFile::original`].

use sakka_media::variants::VARIANTS_DIR;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Mp4,
    Av1,
    Thumbnail,
}

/// A file made from a video, by its media name.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct VideoFile {
    pub(super) name: String,
    /// The media name of the video.
    pub(super) original: String,
    kind: Kind,
}

impl VideoFile {
    /// `None` when `name` is not one that a video's thumbnail or automatic
    /// encode is stored under.
    pub(super) fn parse(name: &str) -> Option<Self> {
        // `.av1.mp4` also ends in `.mp4`, and no video has the extension
        // `av1`.
        let (stem, kind) = [
            (".av1.mp4", Kind::Av1),
            (".mp4", Kind::Mp4),
            (".thumb.jpg", Kind::Thumbnail),
        ]
        .into_iter()
        .find_map(|(suffix, kind)| Some((name.strip_suffix(suffix)?, kind)))?;
        let (folder, file) = stem.rsplit_once('/')?;
        let parent = folder.strip_suffix(VARIANTS_DIR)?;
        if !parent.is_empty() && !parent.ends_with('/') {
            return None;
        }
        let original = format!("{parent}{file}");
        let is_video = baitai_media::is_video_convertible(&original)
            && crate::media_read::validate_name(&original).is_ok();
        is_video.then(|| Self {
            name: name.to_owned(),
            original,
            kind,
        })
    }

    /// Whether the file belongs to the current version of its video. An
    /// encode does once its job is done, which is when pages link it. Moving
    /// or deleting the video removes its thumbnail, so a stored one always
    /// does.
    pub(super) async fn is_current(&self, pool: &sakka_db::Pool) -> anyhow::Result<bool> {
        if self.kind == Kind::Thumbnail {
            return Ok(true);
        }
        let has_av1 = sakka_db::baitai_jobs::video_variant(pool, &self.original).await?;
        Ok(has_av1.is_some_and(|has_av1| has_av1 || self.kind == Kind::Mp4))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_names_give_their_video() {
        use sakka_content::video_paths::video_variant_path;
        for original in [
            "clip.mov",
            "news/clip.mp4",
            "news/a.av1.mp4",
            "a/b/clip.webm",
        ] {
            for (name, kind) in [
                (video_variant_path(original, "mp4"), Kind::Mp4),
                (video_variant_path(original, "av1"), Kind::Av1),
                (
                    sakka_media::variants::thumbnail_path(original),
                    Kind::Thumbnail,
                ),
            ] {
                let expected = VideoFile {
                    name: name.clone(),
                    original: original.to_owned(),
                    kind,
                };
                assert_eq!(VideoFile::parse(&name), Some(expected), "{name}");
            }
        }
    }

    #[test]
    fn other_names_give_nothing() {
        for name in [
            "clip.mp4",
            ".variants/.mp4",
            ".variants/clip.mp4",
            ".variants/clip.mov.encode-7.mp4",
            ".variants/photo.png.webp",
            ".variants/photo.png.thumb.jpg",
            ".variants/.clip.mov.mp4",
            ".variants/.variants/clip.mov.mp4",
            ".variants/news/clip.mov.mp4",
            ".hidden/.variants/clip.mov.mp4",
            "news.variants/clip.mov.mp4",
            "news/../.variants/clip.mov.mp4",
            "news\\.variants/clip.mov.mp4",
            "/.variants/clip.mov.mp4",
        ] {
            assert_eq!(VideoFile::parse(name), None, "{name}");
        }
    }
}
