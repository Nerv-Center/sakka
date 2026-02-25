use anyhow::{Context, Result};
use async_trait::async_trait;
use s3::bucket::Bucket;
use s3::creds::Credentials;
use s3::Region;

use crate::config::MediaConfig;

use super::{MediaBackend, MediaEntry};

pub struct S3Backend {
    bucket: Box<Bucket>,
    public_url: String,
}

impl S3Backend {
    pub fn new(config: &MediaConfig) -> Result<Self> {
        let endpoint = config
            .endpoint
            .as_deref()
            .context("media.endpoint is required for S3 backend")?;
        let bucket_name = config
            .bucket
            .as_deref()
            .context("media.bucket is required for S3 backend")?;
        let region_name = config.region.as_deref().unwrap_or("us-east-1");
        let access_key = config
            .access_key
            .as_deref()
            .context("media.access_key is required for S3 backend")?;
        let secret_key = config
            .secret_key
            .as_deref()
            .context("media.secret_key is required for S3 backend")?;
        let public_url = config
            .public_url
            .as_deref()
            .context("media.public_url is required for S3 backend")?
            .trim_end_matches('/')
            .to_string();

        let region = Region::Custom {
            region: region_name.to_string(),
            endpoint: endpoint.to_string(),
        };

        let credentials =
            Credentials::new(Some(access_key), Some(secret_key), None, None, None)
                .context("Failed to create S3 credentials")?;

        let mut bucket = Bucket::new(bucket_name, region, credentials)
            .context("Failed to create S3 bucket handle")?;

        if config.path_style {
            bucket = bucket.with_path_style();
        }

        Ok(Self {
            bucket,
            public_url,
        })
    }
}

#[async_trait]
impl MediaBackend for S3Backend {
    async fn upload(
        &self,
        filename: &str,
        data: &[u8],
        content_type: &str,
    ) -> Result<MediaEntry> {
        let safe_name = filename.replace(['/', '\\'], "_");
        if safe_name.is_empty() || safe_name.starts_with('.') {
            anyhow::bail!("Invalid filename: '{}'", filename);
        }

        self.bucket
            .put_object_with_content_type(&safe_name, data, content_type)
            .await
            .with_context(|| format!("Failed to upload {} to S3", safe_name))?;

        let url = format!("{}/{}", self.public_url, safe_name);

        Ok(MediaEntry {
            url,
            name: safe_name,
            size: data.len() as u64,
        })
    }

    async fn delete(&self, filename: &str) -> Result<()> {
        if filename.is_empty()
            || filename.starts_with('.')
            || filename.contains('/')
            || filename.contains('\\')
            || filename.contains('\0')
            || filename == ".."
        {
            anyhow::bail!("Invalid filename: '{}'", filename);
        }

        self.bucket
            .delete_object(filename)
            .await
            .with_context(|| format!("Failed to delete {} from S3", filename))?;

        Ok(())
    }

    async fn list(&self) -> Result<Vec<MediaEntry>> {
        let results = self
            .bucket
            .list("".to_string(), None)
            .await
            .context("Failed to list S3 objects")?;

        let mut entries = Vec::new();

        for result in &results {
            for object in &result.contents {
                let name = &object.key;

                // Skip hidden files and nested keys
                if name.starts_with('.') || name.contains('/') {
                    continue;
                }

                let size = object.size as u64;
                let url = format!("{}/{}", self.public_url, name);

                entries.push(MediaEntry {
                    url,
                    name: name.clone(),
                    size,
                });
            }
        }

        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }
}
