//! Mandatory Access Control — policy types and evaluation.
//!
//! Policies control who can log in from which network zone and whether
//! MFA is required. Per-role policies provide defaults; per-user
//! policies override them for specific accounts.

use crate::NetworkZone;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// MFA requirement for a network zone.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MfaRequirement {
    /// MFA used if enrolled, not required (current default behavior).
    #[default]
    Optional,
    /// MFA must be completed. Login denied if not enrolled.
    Required,
    /// Skip MFA even if enrolled (trusted network).
    Exempt,
}

/// Policy for a single network zone.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZonePolicy {
    #[serde(default = "default_true")]
    pub allowed: bool,
    #[serde(default)]
    pub mfa: MfaRequirement,
}

fn default_true() -> bool {
    true
}

impl Default for ZonePolicy {
    fn default() -> Self {
        Self {
            allowed: true,
            mfa: MfaRequirement::Optional,
        }
    }
}

/// Policies keyed by network zone.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ZonePolicies {
    #[serde(default)]
    pub local: ZonePolicy,
    #[serde(default)]
    pub lan: ZonePolicy,
    #[serde(default)]
    pub wan: ZonePolicy,
}

impl ZonePolicies {
    pub fn get(&self, zone: NetworkZone) -> &ZonePolicy {
        match zone {
            NetworkZone::Local => &self.local,
            NetworkZone::Lan => &self.lan,
            NetworkZone::Wan => &self.wan,
        }
    }
}

/// Role-level MAC policies. Key = role name (admin, editor, author, etc.)
pub type RolePolicies = HashMap<String, ZonePolicies>;

/// User-level MAC policy overrides. Key = user_id.
pub type UserPolicies = HashMap<i64, ZonePolicies>;

/// Complete MAC configuration.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MacConfig {
    #[serde(default)]
    pub roles: RolePolicies,
    #[serde(default)]
    pub users: UserPolicies,
}

/// Result of evaluating a MAC policy against a login attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MacDecision {
    /// Login allowed, MFA handling as specified.
    Allow(MfaRequirement),
    /// Login denied — zone not allowed for this role/user.
    Deny,
}

/// Require MFA for administrators outside localhost even if stored policy
/// marks that zone optional or exempt. This floor applies to every
/// interactive authentication path and to new administrator invitations.
pub fn enforce_admin_nonlocal_mfa(
    decision: MacDecision,
    role: &str,
    zone: NetworkZone,
) -> MacDecision {
    match decision {
        MacDecision::Allow(MfaRequirement::Optional | MfaRequirement::Exempt)
            if role == "admin" && zone != NetworkZone::Local =>
        {
            MacDecision::Allow(MfaRequirement::Required)
        }
        other => other,
    }
}

impl MacConfig {
    /// Evaluate the MAC policy for a login attempt.
    ///
    /// Resolution order: user override > role policy > default (allow, optional).
    pub fn evaluate(&self, user_id: i64, role: &str, zone: NetworkZone) -> MacDecision {
        // 1. Check user-level override first
        if let Some(user_policy) = self.users.get(&user_id) {
            let zp = user_policy.get(zone);
            return if zp.allowed {
                MacDecision::Allow(zp.mfa)
            } else {
                MacDecision::Deny
            };
        }

        // 2. Check role-level policy
        if let Some(role_policy) = self.roles.get(role) {
            let zp = role_policy.get(zone);
            return if zp.allowed {
                MacDecision::Allow(zp.mfa)
            } else {
                MacDecision::Deny
            };
        }

        // 3. Default: allow with optional MFA
        MacDecision::Allow(MfaRequirement::Optional)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn admin_strict_config() -> MacConfig {
        MacConfig {
            roles: HashMap::from([(
                "admin".to_string(),
                ZonePolicies {
                    local: ZonePolicy {
                        allowed: true,
                        mfa: MfaRequirement::Exempt,
                    },
                    lan: ZonePolicy {
                        allowed: true,
                        mfa: MfaRequirement::Optional,
                    },
                    wan: ZonePolicy {
                        allowed: true,
                        mfa: MfaRequirement::Required,
                    },
                },
            )]),
            users: HashMap::new(),
        }
    }

    #[test]
    fn admin_local_exempt() {
        let cfg = admin_strict_config();
        assert_eq!(
            cfg.evaluate(1, "admin", NetworkZone::Local),
            MacDecision::Allow(MfaRequirement::Exempt),
        );
    }

    #[test]
    fn admin_lan_optional() {
        let cfg = admin_strict_config();
        assert_eq!(
            cfg.evaluate(1, "admin", NetworkZone::Lan),
            MacDecision::Allow(MfaRequirement::Optional),
        );
    }

    #[test]
    fn admin_wan_required() {
        let cfg = admin_strict_config();
        assert_eq!(
            cfg.evaluate(1, "admin", NetworkZone::Wan),
            MacDecision::Allow(MfaRequirement::Required),
        );
    }

    #[test]
    fn unconfigured_role_defaults_allow_optional() {
        let cfg = admin_strict_config();
        assert_eq!(
            cfg.evaluate(1, "author", NetworkZone::Wan),
            MacDecision::Allow(MfaRequirement::Optional),
        );
    }

    #[test]
    fn user_override_trumps_role() {
        let cfg = MacConfig {
            roles: HashMap::from([(
                "admin".to_string(),
                ZonePolicies {
                    wan: ZonePolicy {
                        allowed: true,
                        mfa: MfaRequirement::Required,
                    },
                    ..Default::default()
                },
            )]),
            users: HashMap::from([(
                42,
                ZonePolicies {
                    wan: ZonePolicy {
                        allowed: true,
                        mfa: MfaRequirement::Exempt,
                    },
                    ..Default::default()
                },
            )]),
        };
        assert_eq!(
            cfg.evaluate(42, "admin", NetworkZone::Wan),
            MacDecision::Allow(MfaRequirement::Exempt),
        );
        assert_eq!(
            cfg.evaluate(99, "admin", NetworkZone::Wan),
            MacDecision::Allow(MfaRequirement::Required),
        );
    }

    #[test]
    fn zone_denied() {
        let cfg = MacConfig {
            roles: HashMap::from([(
                "admin".to_string(),
                ZonePolicies {
                    wan: ZonePolicy {
                        allowed: false,
                        mfa: MfaRequirement::Optional,
                    },
                    ..Default::default()
                },
            )]),
            users: HashMap::new(),
        };
        assert_eq!(
            cfg.evaluate(1, "admin", NetworkZone::Wan),
            MacDecision::Deny
        );
    }

    #[test]
    fn empty_config_allows_everything() {
        let cfg = MacConfig::default();
        assert_eq!(
            cfg.evaluate(1, "admin", NetworkZone::Wan),
            MacDecision::Allow(MfaRequirement::Optional),
        );
    }

    #[test]
    fn roundtrip_json() {
        let cfg = admin_strict_config();
        let json = serde_json::to_string(&cfg).unwrap();
        let parsed: MacConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(
            parsed.evaluate(1, "admin", NetworkZone::Wan),
            MacDecision::Allow(MfaRequirement::Required),
        );
    }
}
