//! Control, attack and existence runs for one route fixture.
//!
//! Control: the named actor gets a 2xx, and the body or headers contain the
//! expected marker. A failed control means the fixture is broken; it is never
//! counted as a pass. Attack: every attacker sends every case, and any marker
//! that actor may not see, found in the body or a header value, is a leak.
//! A marker the request itself names in its URI is skipped there, since an
//! error message may echo it; the existence run covers that case instead.
//! Existence: for a case that names a private item, an attacker who may not
//! see the item must get the same status and the same body (with the name
//! replaced) as for a name that never existed.

use super::markers::{Actor, Marker, may_see};
use super::world::{Reply, World};
use axum::http::Method;
use std::sync::OnceLock;
use tokio::sync::OnceCell;

/// What the control run must show.
pub(super) enum Control {
    /// `actor` gets a 2xx whose body or headers contain `marker`.
    Shows(Actor, Marker),
    /// `actor` gets a 2xx; the route returns no seeded item, for `reason`.
    Answers(Actor, &'static str),
}

/// A private name in the URI and a never-existing replacement for it.
pub(super) struct Absent {
    /// The marker whose seers may learn the item exists.
    pub(super) item: Marker,
    pub(super) real: String,
    pub(super) fake: String,
}

pub(super) struct Case {
    pub(super) uri: String,
    pub(super) control: Control,
    /// Markers this URI reveals to whoever holds it: a capability in the URL.
    pub(super) grants: Vec<Marker>,
    pub(super) absent: Option<Absent>,
}

impl Case {
    pub(super) fn shows(uri: impl Into<String>, actor: Actor, marker: Marker) -> Case {
        Case {
            uri: uri.into(),
            control: Control::Shows(actor, marker),
            grants: Vec::new(),
            absent: None,
        }
    }

    pub(super) fn answers(uri: impl Into<String>, actor: Actor, reason: &'static str) -> Case {
        Case {
            uri: uri.into(),
            control: Control::Answers(actor, reason),
            grants: Vec::new(),
            absent: None,
        }
    }

    /// Also compare against a URI where `real` is replaced by `fake`.
    pub(super) fn absent(mut self, item: Marker, real: impl Into<String>) -> Case {
        let real = real.into();
        self.absent = Some(Absent {
            item,
            fake: super::world::ABSENT.to_owned(),
            real,
        });
        self
    }

    /// Also compare against a URI where `real` is replaced by `fake`, for
    /// names with a fixed shape such as ids.
    pub(super) fn absent_as(
        mut self,
        item: Marker,
        real: impl Into<String>,
        fake: impl Into<String>,
    ) -> Case {
        self.absent = Some(Absent {
            item,
            real: real.into(),
            fake: fake.into(),
        });
        self
    }

    pub(super) fn grants(mut self, markers: &[Marker]) -> Case {
        self.grants.extend_from_slice(markers);
        self
    }
}

pub(super) struct Fixture {
    /// The route template exactly as in `ROUTE_POLICIES` or
    /// `OTHER_AUTHED_ROUTES`, or a public site path.
    pub(super) route: &'static str,
    pub(super) cases: fn(&World) -> Vec<Case>,
}

pub(super) fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("walk runtime")
    })
}

/// What a task that ended in a panic panicked with, or why else it ended.
pub(super) fn panic_message(error: tokio::task::JoinError) -> String {
    if !error.is_panic() {
        return error.to_string();
    }
    let panic = error.into_panic();
    panic
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| panic.downcast_ref::<&str>().map(|text| (*text).to_owned()))
        .unwrap_or_else(|| "world build panicked".to_owned())
}

/// The world every route fixture reads. GET routes must not change it.
/// A failed build is kept too, so every test reports it at once instead of
/// building again.
async fn shared_world() -> &'static World {
    static WORLD: OnceCell<Result<World, String>> = OnceCell::const_new();
    let built = WORLD
        .get_or_init(|| async { tokio::spawn(World::build()).await.map_err(panic_message) })
        .await;
    match built {
        Ok(world) => world,
        Err(message) => panic!("shared world build failed: {message}"),
    }
}

/// Runs `body` on the shared world, on the runtime that owns it.
pub(super) fn with_world(
    body: impl for<'a> FnOnce(&'a World) -> std::pin::Pin<Box<dyn Future<Output = ()> + 'a>>,
) {
    runtime().block_on(async {
        let world = shared_world().await;
        body(world).await;
    });
}

/// Runs `fixture` on the shared world and panics with every failure.
pub(super) fn check(fixture: Fixture) {
    with_world(|world| {
        Box::pin(async move {
            let failures = run(world, &fixture).await;
            assert!(
                failures.is_empty(),
                "GET {}:\n  {}",
                fixture.route,
                failures.join("\n  ")
            );
        })
    });
}

/// Text a marker search runs over: every header value, then the body.
fn searchable(reply: &Reply) -> String {
    let mut text = String::new();
    for (name, value) in &reply.headers {
        text.push_str(name.as_str());
        text.push_str(": ");
        text.push_str(&String::from_utf8_lossy(value.as_bytes()));
        text.push('\n');
    }
    text.push_str(&String::from_utf8_lossy(&reply.body));
    text.to_lowercase()
}

fn contains(text: &str, marker: Marker) -> bool {
    text.contains(&marker.text()) || text.contains(&marker.name())
}

/// Markers `actor` may not see that appear in `reply`, each with the string
/// found: the text marker (title, body, file content) or the name marker
/// (slug, file name, user name).
fn forbidden_in(
    actor: Actor,
    uri: &str,
    grants: &[Marker],
    reply: &Reply,
) -> Vec<(Marker, String)> {
    let text = searchable(reply);
    let uri = uri.to_lowercase();
    Marker::all()
        .into_iter()
        .filter(|marker| !may_see(actor, *marker) && !grants.contains(marker))
        .filter(|marker| !contains(&uri, *marker))
        .filter_map(|marker| {
            [marker.text(), marker.name()]
                .into_iter()
                .find(|found| text.contains(found.as_str()))
                .map(|found| (marker, found))
        })
        .collect()
}

fn excerpt(reply: &Reply) -> String {
    let mut text = reply.text().replace('\n', " ");
    if text.len() > 160 {
        let mut end = 160;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

async fn run(world: &World, fixture: &Fixture) -> Vec<String> {
    let mut failures = Vec::new();
    for case in (fixture.cases)(world) {
        let (actor, wanted, reason) = match case.control {
            Control::Shows(actor, marker) => (actor, Some(marker), ""),
            Control::Answers(actor, reason) => (actor, None, reason),
        };
        let reply = world.call(actor, Method::GET, &case.uri, None).await;
        let shown = wanted.is_none_or(|marker| contains(&searchable(&reply), marker));
        if !reply.status.is_success() || !shown {
            failures.push(format!(
                "BROKEN CONTROL: {} as {actor:?} answered {} without {}{reason}: {}",
                case.uri,
                reply.status,
                wanted.map_or("a 2xx, expected for a route that ".to_owned(), |marker| {
                    marker.text()
                }),
                excerpt(&reply)
            ));
            continue;
        }
        for attacker in Actor::ATTACKERS {
            let reply = world.call(attacker, Method::GET, &case.uri, None).await;
            for (marker, found) in forbidden_in(attacker, &case.uri, &case.grants, &reply) {
                failures.push(format!(
                    "LEAKED: GET {} as {attacker:?} answered {} with {found} ({})",
                    case.uri,
                    reply.status,
                    marker.label()
                ));
            }
            if let Some(absent) = &case.absent
                && !may_see(attacker, absent.item)
            {
                let fake_uri = case.uri.replace(&absent.real, &absent.fake);
                let fake = world.call(attacker, Method::GET, &fake_uri, None).await;
                let normal = |reply: &Reply, name: &str| reply.text().replace(name, "{item}");
                if reply.status != fake.status
                    || normal(&reply, &absent.real) != normal(&fake, &absent.fake)
                {
                    failures.push(format!(
                        "EXISTENCE: GET {} as {attacker:?} answered {} \"{}\", a never-existing {} answered {} \"{}\" ({})",
                        case.uri,
                        reply.status,
                        excerpt(&reply),
                        absent.fake,
                        fake.status,
                        excerpt(&fake),
                        absent.item.label()
                    ));
                }
            }
        }
    }
    failures
}
