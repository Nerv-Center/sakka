//! The files a move to another storage has at its destination before the
//! library knows them. Files that were there already are read, never changed
//! or deleted.

use sakka_media::{MediaBackend, UploadNewError};

/// Which storage [`StorageCopy::put_variants`] failed on.
pub(super) enum VersionError {
    Read(anyhow::Error),
    Store(anyhow::Error),
}

#[derive(Default)]
pub(super) struct StorageCopy {
    /// The paths this move wrote, in order.
    written: Vec<String>,
    unread: Vec<String>,
    unowned: bool,
}

impl StorageCopy {
    /// Store `data` at `path`. A file that is there already with the same
    /// bytes counts as copied, so that a move whose answer was lost can be
    /// repeated. It can be the source itself, because two storages can be the
    /// same place: see [`Self::has_unowned`].
    pub(super) async fn put(
        &mut self,
        destination: &dyn MediaBackend,
        path: &str,
        data: &[u8],
        content_type: &str,
    ) -> Result<(), UploadNewError> {
        match destination.upload_new(path, data, content_type).await {
            Ok(_) => {
                self.written.push(path.to_owned());
                Ok(())
            }
            Err(UploadNewError::Conflict) => {
                let existing = destination.get_sized(path, Some(data.len() as u64)).await;
                match existing {
                    Ok(existing) if existing == data => {
                        self.unowned = true;
                        Ok(())
                    }
                    Err(error) if sakka_media::is_unanswered(&error) => {
                        Err(UploadNewError::Rejected(error))
                    }
                    Err(error) => {
                        tracing::warn!(
                            path = %path,
                            error = %format!("{error:#}"),
                            "The file already at the destination could not be read"
                        );
                        Err(UploadNewError::Conflict)
                    }
                    Ok(_) => Err(UploadNewError::Conflict),
                }
            }
            Err(error) => {
                self.unowned |= matches!(error, UploadNewError::Unknown(_));
                Err(error)
            }
        }
    }

    /// Copy what was made from `filename`, a file of `size` bytes, and is kept
    /// beside it. A read of a version has as long as one of the file. Only a
    /// version that the source does not have is left out: one that cannot be
    /// read may exist, and the caller can delete the source afterwards. One
    /// that the source may not show is left out too, see [`Self::unread`].
    pub(super) async fn put_variants(
        &mut self,
        source: &dyn MediaBackend,
        destination: &dyn MediaBackend,
        filename: &str,
        size: u64,
    ) -> Result<(), VersionError> {
        let mut paths = Vec::new();
        if baitai_media::is_image_convertible(filename) {
            let variants = sakka_media::variants::image_variant_paths(filename);
            paths.extend(variants.all().into_iter().map(str::to_owned));
        }
        if baitai_media::is_video_convertible(filename) {
            paths.push(sakka_media::variants::thumbnail_path(filename));
        }
        for path in paths {
            let data = match source.get_sized(&path, Some(size)).await {
                Ok(data) => data,
                Err(error) if sakka_media::is_missing(&error) => continue,
                Err(error) if sakka_media::is_denied(&error) => {
                    tracing::warn!(
                        path = %path,
                        error = %error,
                        "Media is moved without a version that could not be read"
                    );
                    self.unread.push(path);
                    continue;
                }
                Err(error) => return Err(VersionError::Read(error)),
            };
            let content_type = mime_guess::from_path(&path)
                .first_or_octet_stream()
                .to_string();
            self.put(destination, &path, &data, &content_type)
                .await
                .map_err(|error| {
                    VersionError::Store(match error {
                        // Not the name of the file itself, so not a plain
                        // conflict to the caller.
                        UploadNewError::Conflict => anyhow::anyhow!(
                            "the destination has a file at {path} that is not this version or could \
                             not be read"
                        ),
                        error => error.into(),
                    })
                })?;
        }
        Ok(())
    }

    /// The versions that were left out although they may exist at the source.
    /// They must not be deleted there.
    pub(super) fn unread(&self) -> &[String] {
        &self.unread
    }

    /// Delete what this move wrote, the file itself last.
    pub(super) async fn delete_written(
        &self,
        destination: &dyn MediaBackend,
    ) -> anyhow::Result<()> {
        for path in self.written.iter().rev() {
            destination.delete(path).await?;
        }
        Ok(())
    }

    /// Whether the destination may hold a copy that [`Self::delete_written`]
    /// leaves: one that was there before, or one whose result is unknown. The
    /// source must then never be deleted, since it can be that same copy.
    pub(super) fn has_unowned(&self) -> bool {
        self.unowned
    }
}
