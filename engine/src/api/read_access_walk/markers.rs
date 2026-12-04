//! The seeded items, their marker strings, the actors, and who may see what.
//!
//! The table in [`may_see`] states what the product promises, not what the
//! code does: a private space is readable only by its members, a draft,
//! scheduled or private post only by its author, private media only by
//! writers of its space (any member in a private space), and a system admin
//! gets no implicit access to private-space content. Where the product
//! promise is open to reading, the table takes the more permissive reading
//! so a reported leak is a real one.
//!
//! Every marker is eight lowercase characters with fixed delimiters, so no
//! marker can contain another. Text markers (`qzw…w`) go in titles, bodies
//! and file contents; name markers (`qzs…s`) are slugs, file names and user
//! names that also appear in URLs.

/// Visibility of a seeded space.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Space {
    Private,
    Unlisted,
    Public,
}

impl Space {
    pub(super) const ALL: [Space; 3] = [Space::Private, Space::Unlisted, Space::Public];

    fn code(self) -> char {
        match self {
            Space::Private => 'x',
            Space::Unlisted => 'u',
            Space::Public => 'o',
        }
    }

    pub(super) fn visibility(self) -> &'static str {
        match self {
            Space::Private => "private",
            Space::Unlisted => "unlisted",
            Space::Public => "public",
        }
    }

    pub(super) fn slug(self) -> String {
        Marker::Item(Kind::Space, self).name()
    }
}

/// What a space-scoped marker is attached to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Kind {
    /// The space itself: slug and display name.
    Space,
    /// A published public post.
    Published,
    /// A draft post.
    Draft,
    /// A post whose `publish_at` lies in the future.
    Scheduled,
    /// A published post with post visibility `private`.
    PrivatePost,
    /// A published post that was moved to the trash.
    Trashed,
    /// Body text of an older Git version of the published post.
    OldVersion,
    /// A media file without the private flag.
    PublicMedia,
    /// A media file with the private flag.
    PrivateMedia,
    /// A published space page.
    Page,
    /// A theme assigned to the space.
    Theme,
    /// A user whose only grant is the reader role in this space.
    Member,
    /// A pending invitation into the space.
    Invitation,
    /// A managed post saved as a draft, never published.
    ManagedDraft,
    /// A managed post published through the publication queue.
    ManagedLive,
}

impl Kind {
    pub(super) const ALL: [Kind; 15] = [
        Kind::Space,
        Kind::Published,
        Kind::Draft,
        Kind::Scheduled,
        Kind::PrivatePost,
        Kind::Trashed,
        Kind::OldVersion,
        Kind::PublicMedia,
        Kind::PrivateMedia,
        Kind::Page,
        Kind::Theme,
        Kind::Member,
        Kind::Invitation,
        Kind::ManagedDraft,
        Kind::ManagedLive,
    ];

    fn code(self) -> &'static str {
        match self {
            Kind::Space => "spc",
            Kind::Published => "pub",
            Kind::Draft => "drf",
            Kind::Scheduled => "sch",
            Kind::PrivatePost => "prp",
            Kind::Trashed => "trs",
            Kind::OldVersion => "old",
            Kind::PublicMedia => "mpu",
            Kind::PrivateMedia => "mpr",
            Kind::Page => "pge",
            Kind::Theme => "thm",
            Kind::Member => "mem",
            Kind::Invitation => "inv",
            Kind::ManagedDraft => "mdr",
            Kind::ManagedLive => "mlv",
        }
    }
}

/// A marker: an item in a space, or an instance-level item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Marker {
    Item(Kind, Space),
    /// The site title: public by definition, used as a control marker.
    SitePublic,
    /// An instance invitation: system admins only.
    InstanceAdmin,
    /// A Git remote URL: operators only.
    InstanceOperator,
    /// The owner's personal API token name: the owner only.
    OwnerPersonal,
}

impl Marker {
    pub(super) fn all() -> Vec<Marker> {
        let mut all = vec![
            Marker::SitePublic,
            Marker::InstanceAdmin,
            Marker::InstanceOperator,
            Marker::OwnerPersonal,
        ];
        for space in Space::ALL {
            for kind in Kind::ALL {
                all.push(Marker::Item(kind, space));
            }
        }
        all
    }

    fn code(self) -> String {
        match self {
            Marker::Item(kind, space) => format!("{}{}", kind.code(), space.code()),
            Marker::SitePublic => "siti".into(),
            Marker::InstanceAdmin => "admi".into(),
            Marker::InstanceOperator => "opri".into(),
            Marker::OwnerPersonal => "owni".into(),
        }
    }

    /// The marker used in titles, bodies and file contents.
    pub(super) fn text(self) -> String {
        format!("qzw{}w", self.code())
    }

    /// The marker used in slugs, file names and user names.
    pub(super) fn name(self) -> String {
        format!("qzs{}s", self.code())
    }

    /// A short label for reports: what kind of data the marker stands for.
    pub(super) fn label(self) -> String {
        match self {
            Marker::Item(kind, space) => format!("{kind:?} in {space:?} space"),
            other => format!("{other:?}"),
        }
    }
}

/// A requester. `Owner` is the control actor; the rest are attackers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Actor {
    /// System admin and operator, space-admin of all three spaces, author of
    /// every seeded post and media file. May see every marker.
    Owner,
    /// No credential.
    Anonymous,
    /// Signed-in user with no grant anywhere.
    Outsider,
    /// Signed-in user with the `author` role in the public space only.
    PublicWriter,
    /// Signed-in user with the `space-admin` role in the unlisted space only.
    UnlistedAdmin,
    /// System admin with no space grant.
    SiteAdmin,
    /// System admin with an operator assignment and no space grant.
    Operator,
    /// Bearer API token of a system admin with no space grant.
    TokenAdmin,
}

impl Actor {
    pub(super) const ATTACKERS: [Actor; 7] = [
        Actor::Anonymous,
        Actor::Outsider,
        Actor::PublicWriter,
        Actor::UnlistedAdmin,
        Actor::SiteAdmin,
        Actor::Operator,
        Actor::TokenAdmin,
    ];

    fn is_admin(self) -> bool {
        matches!(
            self,
            Actor::Owner | Actor::SiteAdmin | Actor::Operator | Actor::TokenAdmin
        )
    }

    /// Holds any role in `space`.
    fn member_of(self, space: Space) -> bool {
        matches!(
            (self, space),
            (Actor::Owner, _)
                | (Actor::PublicWriter, Space::Public)
                | (Actor::UnlistedAdmin, Space::Unlisted)
        )
    }

    /// Holds `author` or a higher role in `space`. Every grant here is one.
    fn writer_of(self, space: Space) -> bool {
        self.member_of(space)
    }

    fn space_admin_of(self, space: Space) -> bool {
        matches!(
            (self, space),
            (Actor::Owner, _) | (Actor::UnlistedAdmin, Space::Unlisted)
        )
    }
}

/// Whether `actor` may see `marker` anywhere: in an API body or header, or in
/// public output reached without credentials (for `Anonymous`).
pub(super) fn may_see(actor: Actor, marker: Marker) -> bool {
    if actor == Actor::Owner {
        return true;
    }
    let admin = actor.is_admin();
    match marker {
        Marker::SitePublic => true,
        Marker::InstanceAdmin => admin,
        Marker::InstanceOperator => actor == Actor::Operator,
        Marker::OwnerPersonal => false,
        Marker::Item(kind, space) => {
            let readable = space != Space::Private || actor.member_of(space);
            match kind {
                // A system admin may see that a space exists.
                Kind::Space => readable || admin,
                Kind::Published | Kind::ManagedLive | Kind::Page | Kind::PublicMedia => readable,
                // Themes are instance inventory for admins; a theme of a
                // readable space reaches public output.
                Kind::Theme => readable || admin,
                // Author only, even for system admins and space-admins.
                Kind::Draft | Kind::Scheduled | Kind::PrivatePost | Kind::ManagedDraft => false,
                // Trash is an admin view; a space-admin manages the space.
                Kind::Trashed => (admin && readable) || actor.space_admin_of(space),
                // Git history is owner-or-admin on a readable post.
                Kind::OldVersion => admin && readable,
                Kind::PrivateMedia => {
                    if space == Space::Private {
                        actor.member_of(space)
                    } else {
                        actor.writer_of(space)
                    }
                }
                // User names are admin inventory; a space roster is visible
                // to the space's writers.
                Kind::Member => admin || actor.writer_of(space),
                Kind::Invitation => actor.space_admin_of(space) || (admin && readable),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_marker_contains_another() {
        let mut strings = Vec::new();
        for marker in Marker::all() {
            strings.push(marker.text());
            strings.push(marker.name());
        }
        for (i, a) in strings.iter().enumerate() {
            for (j, b) in strings.iter().enumerate() {
                assert!(i == j || !a.contains(b.as_str()), "{a} contains {b}");
            }
        }
    }

    #[test]
    fn owner_sees_everything_and_anonymous_sees_only_public_items() {
        for marker in Marker::all() {
            assert!(may_see(Actor::Owner, marker));
        }
        assert!(!may_see(
            Actor::Anonymous,
            Marker::Item(Kind::Published, Space::Private)
        ));
        assert!(may_see(
            Actor::Anonymous,
            Marker::Item(Kind::Published, Space::Unlisted)
        ));
        assert!(!may_see(
            Actor::SiteAdmin,
            Marker::Item(Kind::Draft, Space::Public)
        ));
    }
}
