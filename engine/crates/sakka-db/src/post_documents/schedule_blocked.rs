//! Whether the schedule of a post is blocked, and for which time. The Posts
//! list, its filter, its count and the editor all read it from here.
//!
//! A post is blocked while its publication time does not publish it
//! (`reach::refused_schedule`), or while its editor schedule is `blocked` and
//! readers have no version of it. A new schedule replaces both.

/// What [`managed_time`] reads beside the document head `h`: its live version
/// `v`, the index row `lp` of its live copy and its open schedule `sch`.
pub(super) const LIVE_JOINS: &str =
    "LEFT JOIN post_document_versions v ON v.post_id=h.post_id AND v.version=h.live_version
 LEFT JOIN posts lp ON h.live_version IS NOT NULL AND lp.space=h.space AND lp.category=h.category AND lp.slug=h.slug
 LEFT JOIN post_document_schedules sch ON sch.post_id=h.post_id AND sch.state IN ('waiting','blocked')";

/// The blocked time of the document head `h`, or NULL. Needs [`LIVE_JOINS`].
pub(super) fn managed_time() -> String {
    format!(
        "CASE WHEN sch.state='waiting' THEN NULL WHEN {} THEN lp.publish_at \
         WHEN sch.state='blocked' AND COALESCE(v.draft,TRUE)=TRUE THEN sch.due_at ELSE NULL END",
        crate::reach::refused_schedule("lp")
    )
}

/// The blocked time of the file post in the `posts` row `p` for its author, or
/// NULL. The user `q.user_id` who only has the draft shared is not told.
pub(super) fn file_time() -> String {
    format!(
        "CASE WHEN p.author_id=q.user_id AND {} THEN p.publish_at ELSE NULL END",
        crate::reach::refused_schedule("p")
    )
}
