//! Sign-in and link protocol rules through the API router: share link
//! lifetimes, share links whose maker lost access, lifetimes and counts
//! taken from requests, invitations bound to a provider identity, the
//! passkey sign counter, password re-checks by a signed-in caller, and OIDC
//! callback claims.
//!
//! Each test asserts that a credential, link or invitation is refused where
//! its own rule says so and never lives past the lifetime its rule allows.

mod invitation_binding;
mod lifetimes;
mod oidc_claims;
mod oidc_provider;
mod passkey_counter;
mod passkey_signer;
mod password_rechecks;
mod share_link;
mod share_link_maker;

use crate::api::admission_attacks::Harness;

/// The space and private post the share link tests mint links for.
pub(super) const SPACE: &str = "example";
pub(super) const CATEGORY: &str = "general";
pub(super) const POST: &str = "private-post";

/// A public space holding one published private post with its source file,
/// written by the harness operator.
pub(super) async fn seed_private_post(h: &Harness) {
    crate::api::rbac_http_test::seed_space(h.pool(), &h.state.project_dir, SPACE, "public").await;
    sakka_db::posts::upsert(
        h.pool(),
        &sakka_db::posts::PostRow {
            space: SPACE.into(),
            category: CATEGORY.into(),
            slug: POST.into(),
            title: "Synthetic private post".into(),
            date: "2026-10-30".into(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: sakka_content::content::post_visibility::PostVisibility::Private,
            publish_at: None,
            content_type: "post".into(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".into(),
            file_mtime: 1000,
            author_id: Some(h.operator_id),
            license: None,
            cover: None,
        },
    )
    .await
    .unwrap();
    let category = h
        .state
        .project_dir
        .join("content")
        .join(SPACE)
        .join(CATEGORY);
    std::fs::create_dir_all(&category).unwrap();
    std::fs::write(
        category.join(format!("{POST}.typ")),
        "---\ntitle = \"Synthetic private post\"\ndate = \"2026-10-30\"\n\
         visibility = \"private\"\n---\n\nSynthetic body.\n",
    )
    .unwrap();
}

/// Seconds since the Unix epoch.
pub(super) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// Unpadded base64url, as WebAuthn and JWTs write bytes.
pub(super) fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..=chunk.len() {
            out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

#[test]
fn base64url_matches_known_values() {
    assert_eq!(base64url(b""), "");
    assert_eq!(base64url(b"f"), "Zg");
    assert_eq!(base64url(b"fo"), "Zm8");
    assert_eq!(base64url(b"foo"), "Zm9v");
    assert_eq!(base64url(&[0xfb, 0xff]), "-_8");
}
