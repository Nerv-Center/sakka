//! Which attack covers each way in.
//!
//! Every kind of sign-in proof names a firewall race and a zone race through
//! the router, and every credential the request host accepts names the zone
//! attack (minted on localhost without MFA, used from the LAN and from the
//! WAN) or a written exemption. The attacks are named as functions, so
//! renaming or removing one breaks this file, and the matches are exhaustive,
//! so a new kind needs an entry.

use sakka_db::admission::ProofKind;

/// The attack for one slot, or why there is none.
enum Covered {
    Attack(fn()),
    Exempt(&'static str),
}
use Covered::{Attack, Exempt};

/// The firewall race and the zone race for `kind`.
fn proof_races(kind: ProofKind) -> [Covered; 2] {
    match kind {
        ProofKind::Password => [
            Attack(super::password::password_session_refused_when_address_block_lands_during_request),
            Attack(super::password::password_session_refused_when_wan_deny_lands_after_policy_check),
        ],
        ProofKind::Passkey => [
            Attack(super::passkey::passkey_session_refused_when_address_block_lands_during_request),
            Attack(super::passkey::passkey_session_refused_when_wan_deny_lands_after_policy_check),
        ],
        ProofKind::Oidc => [
            Attack(super::oidc::oidc_session_refused_when_address_block_lands_during_callback),
            Attack(super::oidc::oidc_session_network_policy_change_waits_for_in_flight_callback),
        ],
        ProofKind::Totp => [
            Attack(super::totp::totp_session_refused_when_address_block_lands_during_request),
            Attack(super::totp::totp_session_refused_when_wan_deny_lands_after_policy_check),
        ],
        ProofKind::SetupToken => [
            Attack(
                super::registration::first_admin_setup_refused_when_address_block_lands_during_request,
            ),
            Exempt(
                "the setup token is accepted only while no account exists, and changing the \
                 network policy through the router needs an administrator",
            ),
        ],
    }
}

/// Every credential the request host accepts.
#[derive(Debug, Clone, Copy)]
enum CredentialKind {
    /// A session, by cookie or bearer value.
    Session,
    /// A personal API token (`scope = 'user'`).
    PersonalToken,
    /// The instance API token.
    InstanceToken,
    /// The single-use ticket for the editor's LSP WebSocket.
    LspTicket,
    /// A baitai worker token (`scope = 'baitai'`).
    BaitaiWorkerToken,
    /// A baitai submit key.
    SubmitKey,
    /// A signed media capability URL.
    MediaCapability,
}

impl CredentialKind {
    const ALL: [Self; 7] = [
        Self::Session,
        Self::PersonalToken,
        Self::InstanceToken,
        Self::LspTicket,
        Self::BaitaiWorkerToken,
        Self::SubmitKey,
        Self::MediaCapability,
    ];
}

/// The zone attack from the LAN and from the WAN for `kind`.
fn zone_attacks(kind: CredentialKind) -> [Covered; 2] {
    use super::{credential_zones as zones, lan_credentials as lan};
    match kind {
        // One attack presents both the session and the personal token.
        CredentialKind::Session | CredentialKind::PersonalToken => [
            Attack(lan::localhost_admin_credentials_refused_from_lan_without_mfa),
            Attack(lan::localhost_admin_credentials_refused_from_wan_without_mfa),
        ],
        CredentialKind::InstanceToken => [
            Attack(zones::instance_token_refused_on_admin_route_from_lan),
            Attack(zones::instance_token_refused_on_admin_route_from_wan),
        ],
        CredentialKind::LspTicket => [
            Attack(zones::lsp_ticket_minted_on_localhost_refused_from_lan),
            Attack(zones::lsp_ticket_minted_on_localhost_refused_from_wan),
        ],
        CredentialKind::BaitaiWorkerToken => {
            let reason = "a worker token authenticates only the worker API, which off-site \
                          worker machines without a second factor call; its owner's admin role \
                          is rechecked on every request";
            [Exempt(reason), Exempt(reason)]
        }
        CredentialKind::SubmitKey => {
            let reason = "a submit key authenticates a baitai client by role, not a Sakka \
                          account the network policy applies to";
            [Exempt(reason), Exempt(reason)]
        }
        CredentialKind::MediaCapability => {
            let reason = "a capability grants one media object until it expires, not an \
                          account; an authenticated request mints it";
            [Exempt(reason), Exempt(reason)]
        }
    }
}

fn check(slot: &Covered) {
    match slot {
        Attack(attack) => {
            // Naming the attack is the check; it runs as its own test.
            let _: fn() = *attack;
        }
        Exempt(reason) => assert!(reason.len() > 20, "exemption needs a reason"),
    }
}

#[test]
fn every_proof_kind_names_a_firewall_race_and_a_zone_race() {
    for kind in ProofKind::ALL {
        proof_races(kind).iter().for_each(check);
    }
}

/// `CredentialKind::ALL` lists every kind: the exhaustive match gives each
/// its position, so a kind missing from `ALL` leaves a gap.
#[test]
fn every_credential_kind_names_its_zone_attacks_or_an_exemption() {
    fn position(kind: CredentialKind) -> usize {
        match kind {
            CredentialKind::Session => 0,
            CredentialKind::PersonalToken => 1,
            CredentialKind::InstanceToken => 2,
            CredentialKind::LspTicket => 3,
            CredentialKind::BaitaiWorkerToken => 4,
            CredentialKind::SubmitKey => 5,
            CredentialKind::MediaCapability => 6,
        }
    }
    let positions: Vec<usize> = CredentialKind::ALL.into_iter().map(position).collect();
    assert_eq!(positions, (0..=6).collect::<Vec<_>>());
    for kind in CredentialKind::ALL {
        zone_attacks(kind).iter().for_each(check);
    }
}
