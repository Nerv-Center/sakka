//! Versioned generation headers reference exact, individually bounded source rows.
//! Legacy receipts remain readable; no serialization buffer grows with site bodies.
use super::*;
use crate::content_references::Connection;
use anyhow::{Context, ensure};
use sakka_content::content::published_inputs::{PostLocation, PublishedPostInput};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

// JSON can escape each source byte to six bytes. The remaining validated
// identifiers, locations and at most 32 virtual-file hashes fit within 64 KiB.
#[cfg(test)]
tokio::task_local! {
    static SOURCE_SELECTS: std::cell::Cell<usize>;
}

const MAX_INPUT_JSON_BYTES: usize = 8 * 1024 * 1024 * 6 + 64 * 1024;
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Header {
    version: u8,
    suppressed: BTreeSet<PostLocation>,
    inputs: Vec<InputReference>,
    exported_post_ids: BTreeSet<String>,
}
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct InputReference {
    post_id: String,
    sha256: String,
}
fn hash(json: &str) -> String {
    Sha256::digest(json.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn encoded(input: &PublishedPostInput) -> anyhow::Result<String> {
    input.validate()?;
    let json = serde_json::to_string(input)?;
    ensure!(
        json.len() <= MAX_INPUT_JSON_BYTES,
        "Post export input exceeds document limits"
    );
    Ok(json)
}
fn header(overlay: &PublishedInputOverlay, exported: &BTreeSet<String>) -> anyhow::Result<Header> {
    Ok(Header {
        version: 2,
        suppressed: overlay.suppressed.clone(),
        inputs: overlay
            .posts
            .iter()
            .map(|input| {
                Ok(InputReference {
                    post_id: input.post_id.clone(),
                    sha256: hash(&encoded(input)?),
                })
            })
            .collect::<anyhow::Result<_>>()?,
        exported_post_ids: exported.clone(),
    })
}
fn decode_header(json: &str) -> anyhow::Result<Option<Header>> {
    #[derive(Deserialize)]
    struct Version {
        version: Option<u8>,
    }
    let version: Version = serde_json::from_str(json)?;
    if version.version.is_none() {
        return Ok(None);
    }
    let header: Header = serde_json::from_str(json)?;
    ensure!(
        header.version == 2,
        "Unsupported post export receipt version"
    );
    let mut ids = BTreeSet::new();
    for input in &header.inputs {
        ensure!(
            uuid::Uuid::parse_str(&input.post_id)?.to_string() == input.post_id
                && ids.insert(input.post_id.clone()),
            "Invalid post export input identity"
        );
        ensure!(
            input.sha256.len() == 64
                && input
                    .sha256
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
            "Invalid post export input hash"
        );
    }
    ensure!(
        header.exported_post_ids.is_subset(&ids),
        "Exported post is absent from its generation input"
    );
    for location in &header.suppressed {
        location.validate()?;
    }
    Ok(Some(header))
}
async fn read_input(
    conn: &mut Connection,
    generation: &str,
    reference: &InputReference,
) -> anyhow::Result<PublishedPostInput> {
    #[cfg(feature = "sqlite")]
    let sql = "SELECT input_json FROM post_export_inputs WHERE generation=$1 AND post_id=$2 AND length(CAST(input_json AS BLOB))<=$3";
    #[cfg(feature = "postgres")]
    let sql = "SELECT input_json FROM post_export_inputs WHERE generation=$1 AND post_id=$2 AND octet_length(input_json)<=$3";
    #[cfg(test)]
    let _ = SOURCE_SELECTS.try_with(|count| count.set(count.get() + 1));
    let json: Option<String> = sqlx::query_scalar(sq(sql))
        .bind(generation)
        .bind(&reference.post_id)
        .bind(MAX_INPUT_JSON_BYTES as i64)
        .fetch_optional(&mut *conn)
        .await?;
    let json = json.context("Post export input is missing or exceeds document limits")?;
    decode_input(reference, &json)
}
fn decode_input(reference: &InputReference, json: &str) -> anyhow::Result<PublishedPostInput> {
    ensure!(
        hash(json) == reference.sha256,
        "Post export input receipt hash mismatch"
    );
    let input: PublishedPostInput = serde_json::from_str(json)?;
    input.validate()?;
    ensure!(
        input.post_id == reference.post_id,
        "Post export input identity mismatch"
    );
    Ok(input)
}

// All generation-wide readers share this one bounded stream. The callback
// consumes each source immediately; only get() keeps decoded inputs for callers.
async fn visit_inputs(
    conn: &mut Connection,
    generation: &str,
    header: &Header,
    mut visit: impl FnMut(usize, PublishedPostInput) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let references: BTreeMap<_, _> = header
        .inputs
        .iter()
        .enumerate()
        .map(|(index, reference)| (reference.post_id.as_str(), (index, reference)))
        .collect();
    let mut seen = vec![false; header.inputs.len()];
    let mut locations = BTreeSet::new();
    // CASE prevents oversized corrupt values from crossing the database boundary.
    // Its limit parameter precedes the generation parameter for SQLite sq().
    #[cfg(feature = "sqlite")]
    let sql = "SELECT CASE WHEN length(CAST(post_id AS BLOB))=36 THEN post_id ELSE NULL END,CASE WHEN length(CAST(input_json AS BLOB))<=$1 THEN input_json ELSE NULL END FROM post_export_inputs WHERE generation=$2";
    #[cfg(feature = "postgres")]
    let sql = "SELECT CASE WHEN octet_length(post_id)=36 THEN post_id ELSE NULL END,CASE WHEN octet_length(input_json)<=$1 THEN input_json ELSE NULL END FROM post_export_inputs WHERE generation=$2";
    #[cfg(test)]
    let _ = SOURCE_SELECTS.try_with(|count| count.set(count.get() + 1));
    let mut rows = sqlx::query_as::<_, (Option<String>, Option<String>)>(sq(sql))
        .bind(MAX_INPUT_JSON_BYTES as i64)
        .bind(generation)
        .fetch(&mut *conn);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let (post_id, json) = row?;
        let post_id = post_id.context("Invalid post export input identity")?;
        let &(index, reference) = references
            .get(post_id.as_str())
            .context("Post export input receipt rows do not match")?;
        ensure!(
            !std::mem::replace(&mut seen[index], true),
            "Duplicate post export input row"
        );
        let json = json.context("Post export input is missing or exceeds document limits")?;
        let input = decode_input(reference, &json)?;
        ensure!(
            header.suppressed.contains(&input.location) && locations.insert(input.location.clone()),
            "Duplicate or unsuppressed post export input"
        );
        visit(index, input)?;
    }
    ensure!(
        seen.into_iter().all(|seen| seen),
        "Post export input receipt rows do not match"
    );
    Ok(())
}

async fn count_inputs(
    conn: &mut Connection,
    generation: &str,
    expected: usize,
) -> anyhow::Result<()> {
    let count: i64 = sqlx::query_scalar(sq(
        "SELECT COUNT(*) FROM post_export_inputs WHERE generation=$1",
    ))
    .bind(generation)
    .fetch_one(&mut *conn)
    .await?;
    ensure!(
        count == expected as i64,
        "Post export input receipt rows do not match"
    );
    Ok(())
}
pub(super) async fn record(
    conn: &mut Connection,
    id: &str,
    overlay: &PublishedInputOverlay,
    exported: &BTreeSet<String>,
) -> anyhow::Result<bool> {
    let expected = header(overlay, exported)?;
    let existing: Option<String> = sqlx::query_scalar(sq(
        "SELECT receipt_json FROM post_export_generations WHERE generation=$1",
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(json) = existing {
        if let Some(existing) = decode_header(&json)? {
            ensure!(
                existing == expected,
                "Post export generation already captured different input"
            );
            visit_inputs(conn, id, &existing, |index, input| {
                ensure!(
                    input == overlay.posts[index],
                    "Post export generation already captured different input"
                );
                Ok(())
            })
            .await?;
        } else {
            let receipt = get(conn, id)
                .await?
                .context("Post export receipt is missing")?;
            ensure!(
                receipt.overlay == *overlay && receipt.exported_post_ids == *exported,
                "Post export generation already captured different input"
            );
        }
        return Ok(true);
    }
    sqlx::query(sq(
        "INSERT INTO post_export_generations(generation,receipt_json) VALUES($1,$2)",
    ))
    .bind(id)
    .bind(serde_json::to_string(&expected)?)
    .execute(&mut *conn)
    .await?;
    for input in &overlay.posts {
        sqlx::query(sq(
            "INSERT INTO post_export_inputs(generation,post_id,input_json) VALUES($1,$2,$3)",
        ))
        .bind(id)
        .bind(&input.post_id)
        .bind(encoded(input)?)
        .execute(&mut *conn)
        .await?;
    }
    Ok(false)
}
pub(super) async fn get(
    conn: &mut Connection,
    id: &str,
) -> anyhow::Result<Option<PostExportReceipt>> {
    let row: Option<(String, bool)> = sqlx::query_as(sq(
        "SELECT receipt_json,finalized FROM post_export_generations WHERE generation=$1",
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((json, finalized)) = row else {
        return Ok(None);
    };
    let mut receipt = if let Some(header) = decode_header(&json)? {
        let mut posts: Vec<_> = (0..header.inputs.len()).map(|_| None).collect();
        visit_inputs(conn, id, &header, |index, input| {
            posts[index] = Some(input);
            Ok(())
        })
        .await?;
        let posts = posts
            .into_iter()
            .map(|input| input.context("Post export input is missing"))
            .collect::<anyhow::Result<Vec<_>>>()?;
        PostExportReceipt {
            overlay: PublishedInputOverlay {
                suppressed: header.suppressed,
                posts,
            },
            exported_post_ids: header.exported_post_ids,
            finalized,
        }
    } else {
        count_inputs(conn, id, 0).await?;
        serde_json::from_str::<PostExportReceipt>(&json)?
    };
    receipt.overlay.validate()?;
    ensure!(
        receipt.exported_post_ids.iter().all(|id| receipt
            .overlay
            .posts
            .iter()
            .any(|p| &p.post_id == id)),
        "Exported post is absent from its generation input"
    );
    receipt.finalized = finalized;
    Ok(Some(receipt))
}
pub(super) async fn contains_source(
    conn: &mut Connection,
    post: &str,
    raw: &str,
) -> anyhow::Result<bool> {
    let generations: Vec<String> = sqlx::query_scalar("SELECT generation FROM post_export_generations WHERE finalized=FALSE OR generation=(SELECT active_generation FROM post_export_state WHERE id=1)")
        .fetch_all(&mut *conn).await?;
    for generation in generations {
        let json: String = sqlx::query_scalar(sq(
            "SELECT receipt_json FROM post_export_generations WHERE generation=$1",
        ))
        .bind(&generation)
        .fetch_one(&mut *conn)
        .await?;
        if let Some(header) = decode_header(&json)? {
            count_inputs(conn, &generation, header.inputs.len()).await?;
            if let Some(reference) = header.inputs.iter().find(|p| p.post_id == post) {
                let input = read_input(conn, &generation, reference).await?;
                ensure!(
                    header.suppressed.contains(&input.location),
                    "Unsuppressed post export input"
                );
                if input.envelope.raw() == raw {
                    return Ok(true);
                }
            }
        } else if get(conn, &generation)
            .await?
            .context("Post export receipt is missing")?
            .overlay
            .posts
            .iter()
            .any(|p| p.post_id == post && p.envelope.raw() == raw)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Validate retained receipt ownership one bounded source at a time.
pub(super) async fn validate(conn: &mut Connection, id: &str) -> anyhow::Result<Option<bool>> {
    let row: Option<(String, bool)> = sqlx::query_as(sq(
        "SELECT receipt_json,finalized FROM post_export_generations WHERE generation=$1",
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((json, finalized)) = row else {
        return Ok(None);
    };
    if let Some(header) = decode_header(&json)? {
        visit_inputs(conn, id, &header, |_, _| Ok(())).await?;
    } else {
        get(conn, id)
            .await?
            .context("Post export receipt is missing")?;
    }
    Ok(Some(finalized))
}

#[cfg(test)]
mod tests;
