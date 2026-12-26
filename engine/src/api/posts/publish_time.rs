//! What a request may do to the publication time of a post. These checks read
//! the request and the frontmatter only; the caller stores the result.
use crate::api::posts::{ApiError, Frontmatter, UpdatePost};

/// The publication time a request sets: none for an empty value, else a time
/// the content parser accepts. Text it refuses would hide the post until fixed.
pub(super) fn requested_publish_at(value: &str) -> Result<Option<String>, ApiError> {
    if sakka_content::content::publish_at::is_invalid(value) {
        return Err(ApiError::bad_request(
            sakka_content::content::publish_at::INVALID_PUBLISH_AT,
        ));
    }
    Ok(Some(value.to_owned()).filter(|value| !value.is_empty()))
}

/// Whether `publish_at` is a readable time that has not passed.
pub(super) fn still_to_come(publish_at: Option<&str>) -> bool {
    publish_at.is_some_and(|at| {
        !sakka_content::content::publish_at::is_invalid(at)
            && sakka_content::content::publish_at::hidden_by_publish_at(Some(at))
    })
}

/// Whether the change from `previous`, or a new post, makes the time of `next`
/// count: it gives a post that is no draft that time, or turns the draft off
/// while the time is still to come.
pub(crate) fn sets_time(previous: Option<&Frontmatter>, next: &Frontmatter) -> bool {
    let time = next.publish_at.as_deref().filter(|at| !at.is_empty());
    if next.draft || time.is_none() {
        return false;
    }
    previous.is_none_or(|previous| {
        previous.publish_at.as_deref() != time || previous.draft && still_to_come(time)
    })
}

/// Whether the request schedules the post for the time it names.
pub(super) fn requests_schedule(payload: &UpdatePost) -> Result<bool, ApiError> {
    if payload.reschedule != Some(true) {
        return Ok(false);
    }
    let time = payload.publish_at.as_deref().filter(|at| !at.is_empty());
    let Some(time) = time else {
        return Err(ApiError::bad_request("Choose a publish time."));
    };
    // A stored text that is no time would leave the post hidden for good.
    requested_publish_at(time)?;
    // The post would be public at once, which only publishing it may do.
    if !sakka_content::content::publish_at::hidden_by_publish_at(Some(time)) {
        return Err(ApiError::bad_request("The publish time has passed."));
    }
    if payload.draft == Some(true) {
        return Err(ApiError::bad_request("A draft cannot be scheduled."));
    }
    Ok(true)
}
