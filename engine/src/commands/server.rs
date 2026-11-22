//! Database-backed account administration commands.

use crate::commands::*;
use std::io::{self, BufRead, Write};

#[cfg(feature = "serve")]
pub fn reset_password(project_dir: &Path, username: &str) -> Result<()> {
    let _maintenance_lease = crate::maintenance::exclusive(project_dir)?;
    let password = zeroize::Zeroizing::new(rpassword::prompt_password(format!(
        "New password for '{username}': "
    ))?);

    if password.is_empty() {
        return Err(anyhow!("Password cannot be empty"));
    }
    if password.len() < 8 {
        return Err(anyhow!("Password must be at least 8 characters"));
    }
    if password.len() > 256 {
        return Err(anyhow!("Password must be at most 256 characters"));
    }

    let new_hash = crate::api::auth_core::hash_password(&password).map_err(|e| anyhow!("{e}"))?;

    let rt = tokio::runtime::Runtime::new()?;
    let found = rt.block_on(async {
        let pool = sakka_db::init(project_dir).await?;
        sakka_db::users::update_password(&pool, username, &new_hash).await
    })?;

    if found {
        println!("Password updated for '{}'.", username);
    } else {
        println!("User '{}' not found.", username);
    }

    Ok(())
}

/// Baitai key roles. `submit` = clients (POST jobs + read status);
/// `worker` = encoders (claim + report). Pure guard, kept testable.
#[cfg(feature = "serve")]
pub fn validate_baitai_role(role: &str) -> Result<()> {
    match role {
        "submit" | "worker" => Ok(()),
        other => Err(anyhow!(
            "unknown baitai key role '{other}' (expected submit|worker)"
        )),
    }
}

/// `sakka baitai-key …` — mint baitai's own API keys (decoupled from user tokens).
#[cfg(feature = "serve")]
pub fn baitai_key(project_dir: &Path, action: crate::cli::BaitaiKeyAction) -> Result<()> {
    match action {
        crate::cli::BaitaiKeyAction::Create {
            role,
            label,
            owner,
            spaces,
            instance_media,
        } => {
            let scope = submit_key_scope(&role, owner, spaces, instance_media)?;
            baitai_key_create(project_dir, &role, &label, scope)
        }
    }
}

/// Owner username and scope of a submit key, as given on the command line.
#[cfg(feature = "serve")]
struct SubmitKeyScope {
    owner: String,
    spaces: Vec<String>,
    instance_media: bool,
}

/// A submit key needs an owner and a scope; a worker key takes neither.
#[cfg(feature = "serve")]
fn submit_key_scope(
    role: &str,
    owner: Option<String>,
    spaces: Vec<String>,
    instance_media: bool,
) -> Result<Option<SubmitKeyScope>> {
    validate_baitai_role(role)?;
    if role != "submit" {
        if owner.is_some() || !spaces.is_empty() || instance_media {
            return Err(anyhow!(
                "--owner, --space and --instance-media apply only to submit keys"
            ));
        }
        return Ok(None);
    }
    let owner = owner.ok_or_else(|| anyhow!("a submit key needs --owner <username>"))?;
    if spaces.is_empty() && !instance_media {
        return Err(anyhow!(
            "a submit key needs at least one --space <name> or --instance-media"
        ));
    }
    Ok(Some(SubmitKeyScope {
        owner,
        spaces,
        instance_media,
    }))
}

/// Generate a random key, store only its sha256 hash in `baitai_api_keys`, and
/// print the raw key ONCE (it cannot be recovered).
#[cfg(feature = "serve")]
fn baitai_key_create(
    project_dir: &Path,
    role: &str,
    label: &str,
    scope: Option<SubmitKeyScope>,
) -> Result<()> {
    use rand::RngExt;
    validate_baitai_role(role)?;

    let suffix: String = rand::rng()
        .sample_iter(rand::distr::Alphanumeric)
        .take(48)
        .map(char::from)
        .collect();
    let raw = format!("bk_{suffix}");
    let hash = crate::api::auth::sha256_hex(&raw);

    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(async {
        let pool = sakka_db::init(project_dir).await?;
        match scope {
            Some(scope) => {
                let owner = sakka_db::users::find_by_username(&pool, &scope.owner)
                    .await?
                    .ok_or_else(|| anyhow!("no account named '{}'", scope.owner))?;
                sakka_db::baitai_api_keys::create_submit(
                    &pool,
                    &hash,
                    label,
                    sakka_db::baitai_api_keys::SubmitScope {
                        owner_user_id: owner.id,
                        spaces: &scope.spaces,
                        instance_media: scope.instance_media,
                    },
                )
                .await?;
            }
            None => {
                sakka_db::baitai_api_keys::create(&pool, &hash, role, label).await?;
            }
        }
        Ok::<(), anyhow::Error>(())
    })?;

    println!("baitai {role} key '{label}' created. Save this — it is shown once:\n");
    println!("  {raw}");
    Ok(())
}

#[cfg(all(test, feature = "serve"))]
mod baitai_key_tests {
    use super::*;

    #[test]
    fn rejects_unknown_role() {
        assert!(validate_baitai_role("submit").is_ok());
        assert!(validate_baitai_role("worker").is_ok());
        assert!(validate_baitai_role("admin").is_err());
        assert!(validate_baitai_role("").is_err());
    }

    #[test]
    fn submit_key_needs_owner_and_scope() {
        let space = || vec!["news".to_string()];
        assert!(submit_key_scope("submit", None, space(), false).is_err());
        assert!(submit_key_scope("submit", Some("ana".into()), vec![], false).is_err());
        assert!(submit_key_scope("submit", Some("ana".into()), space(), false).is_ok());
        assert!(submit_key_scope("submit", Some("ana".into()), vec![], true).is_ok());
        assert!(submit_key_scope("worker", Some("ana".into()), vec![], false).is_err());
        assert!(
            submit_key_scope("worker", None, vec![], false)
                .unwrap()
                .is_none()
        );
    }
}

/// Classify a stored password hash by scheme. Prefix-based: argon2id hashes
/// start with `$argon2`, bcrypt with `$2a$`/`$2b$`/`$2y$`. Anything else
/// (the OIDC-only dummy, an empty hash) has no usable password.
#[cfg(feature = "serve")]
fn hash_scheme(hash: &str) -> &'static str {
    if hash.starts_with("$argon2") {
        "argon2id"
    } else if hash.starts_with("$2") {
        "bcrypt"
    } else {
        "other"
    }
}

/// Report the password-hash scheme of every account.
///
/// Read-only diagnostic to size the blast radius before the legacy bcrypt
/// verification path is removed: any account still on a bcrypt hash will be
/// locked out once argon2id is the only accepted scheme (recoverable via
/// `sakka reset-password <user>`). After the migration this should report
/// zero bcrypt accounts.
#[cfg(feature = "serve")]
pub fn password_audit(project_dir: &Path) -> Result<()> {
    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(async {
        let pool = sakka_db::init(project_dir).await?;
        let users = sakka_db::users::list(&pool).await?;

        let mut argon2 = 0u32;
        let mut other = 0u32;
        let mut bcrypt: Vec<String> = Vec::new();
        for u in &users {
            match hash_scheme(&u.password_hash) {
                "argon2id" => argon2 += 1,
                "bcrypt" => bcrypt.push(u.username.clone()),
                _ => other += 1,
            }
        }

        let total = users.len();
        println!(
            "Password hash audit ({total} account{}):",
            if total == 1 { "" } else { "s" }
        );
        println!("  argon2id          {argon2}");
        println!("  bcrypt (legacy)   {}", bcrypt.len());
        println!("  other / no login  {other}");

        if bcrypt.is_empty() {
            println!("\nNo legacy bcrypt hashes — safe to remove the bcrypt verification path.");
        } else {
            println!(
                "\nLegacy bcrypt accounts (locked out once bcrypt verify is removed; \
                 recover with `sakka reset-password <user>`):"
            );
            for name in &bcrypt {
                println!("  - {name}");
            }
        }

        Ok::<(), anyhow::Error>(())
    })
}

/// Core logic for creating an admin user. Validates inputs, hashes password,
/// checks for duplicate username, and inserts into DB. Returns the new user ID.
///
/// Separated from `setup()` for testability (no stdin dependency).
#[cfg(feature = "serve")]
async fn create_admin(pool: &sakka_db::Pool, username: &str, password: &str) -> Result<i64> {
    sakka_auth::validate_username(username).map_err(|e| anyhow!("{e}"))?;
    sakka_auth::validate_password(password).map_err(|e| anyhow!("{e}"))?;

    if sakka_db::users::find_by_username(pool, username)
        .await?
        .is_some()
    {
        return Err(anyhow!("Username '{}' is already taken", username));
    }

    let hash = sakka_auth::hash_password(password).map_err(|e| anyhow!("{e}"))?;

    let user_id =
        sakka_db::users::create(pool, username, &hash, sakka_db::users::Role::Admin).await?;

    Ok(user_id)
}

/// Constant-time TOTP verification for CLI use.
/// Same algorithm as `totp_handler::ct_check_totp` but returns `anyhow::Result`.
#[cfg(feature = "serve")]
fn ct_check_totp_cli(totp: &totp_rs::TOTP, code: &str) -> Result<bool> {
    use subtle::ConstantTimeEq;

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();

    let step = totp.step;
    let current = now / step;
    let code_bytes = code.as_bytes();

    let mut valid = 0u8;
    for period in [current.saturating_sub(1), current, current + 1] {
        let expected = totp.generate(period * step);
        if expected.len() == code.len() {
            valid |= expected.as_bytes().ct_eq(code_bytes).unwrap_u8();
        }
    }
    Ok(valid != 0)
}

/// Verify a TOTP code against a base32 secret and persist enrollment on success.
/// Returns `Ok(())` if the code is valid and enrollment was persisted.
#[cfg(feature = "serve")]
async fn verify_and_persist_totp(
    pool: &sakka_db::Pool,
    user_id: i64,
    base32_secret: &str,
    code: &str,
) -> Result<()> {
    use totp_rs::{Algorithm, Secret, TOTP};

    let secret_bytes = Secret::Encoded(base32_secret.to_string())
        .to_bytes()
        .map_err(|e| anyhow!("Invalid TOTP secret: {e}"))?;
    let totp = TOTP::new(Algorithm::SHA1, 6, 1, 30, secret_bytes, None, String::new())
        .map_err(|e| anyhow!("TOTP init error: {e}"))?;

    if !ct_check_totp_cli(&totp, code)? {
        return Err(anyhow!("Invalid authenticator code"));
    }

    sakka_db::totp::set_secret(pool, user_id, base32_secret).await?;
    Ok(())
}

#[cfg(feature = "serve")]
pub fn setup(project_dir: &Path) -> Result<()> {
    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(async {
        let pool = sakka_db::init(project_dir).await?;

        // --- Check for existing admins ---
        let admin_count = sakka_db::users::count_admins(&pool).await?;
        if admin_count > 0 {
            eprintln!(
                "Warning: {} admin account{} already exist{}.",
                admin_count,
                if admin_count == 1 { "" } else { "s" },
                if admin_count == 1 { "s" } else { "" },
            );
            eprint!("Create another admin? [y/N] ");
            io::stderr().flush()?;
            let mut answer = String::new();
            io::stdin().lock().read_line(&mut answer)?;
            if !answer.trim().eq_ignore_ascii_case("y") {
                println!("Aborted.");
                return Ok(());
            }
        }

        // --- Prompt for username ---
        eprint!("Admin username: ");
        io::stderr().flush()?;
        let mut username = String::new();
        io::stdin().lock().read_line(&mut username)?;
        let username = username.trim().to_string();

        // --- Prompt for password (twice) ---
        let password = zeroize::Zeroizing::new(rpassword::prompt_password("Password: ")?);
        let confirm = zeroize::Zeroizing::new(rpassword::prompt_password("Confirm password: ")?);
        if password.as_str() != confirm.as_str() {
            return Err(anyhow!("Passwords do not match"));
        }

        // --- Create admin ---
        let user_id = create_admin(&pool, &username, &password).await?;
        println!("Admin '{}' created (id: {}).", username, user_id);

        // --- Optional TOTP enrollment ---
        eprint!("\nEnroll TOTP (recommended for WAN access)? [Y/n] ");
        io::stderr().flush()?;
        let mut answer = String::new();
        io::stdin().lock().read_line(&mut answer)?;
        let answer = answer.trim();

        if answer.is_empty() || answer.eq_ignore_ascii_case("y") {
            enroll_totp_interactive(&pool, user_id, &username, project_dir).await?;
        } else {
            println!("\nSkipped TOTP enrollment.");
            println!("Enroll later via the admin UI at /_kanri/settings.");
        }

        println!("\nTo assign operator permission: sakka operator grant {username}");
        println!("\nSetup complete. Start the server with: sakka serve");
        Ok(())
    })
}

#[cfg(feature = "serve")]
async fn enroll_totp_interactive(
    pool: &sakka_db::Pool,
    user_id: i64,
    username: &str,
    project_dir: &Path,
) -> Result<()> {
    use rand::RngExt;
    use totp_rs::{Algorithm, Secret, TOTP};

    // --- Generate 160-bit secret ---
    let mut secret_bytes = [0u8; 20];
    rand::rng().fill(&mut secret_bytes);

    let Secret::Encoded(base32) = Secret::Raw(secret_bytes.to_vec()).to_encoded() else {
        unreachable!()
    };

    let issuer = SiteConfig::load(project_dir)
        .map(|c| c.title)
        .unwrap_or_else(|_| "Sakka".to_string());

    let totp = TOTP::new(
        Algorithm::SHA1,
        6,
        1,
        30,
        secret_bytes.to_vec(),
        Some(issuer),
        username.to_string(),
    )
    .map_err(|e| anyhow!("TOTP setup error: {e}"))?;

    let otpauth_uri = totp.get_url();

    // --- Render QR code in terminal ---
    println!("\nScan this QR code with your authenticator app:\n");
    match qrcode::QrCode::new(otpauth_uri.as_bytes()) {
        Ok(qr) => {
            let rendered = qr
                .render::<char>()
                .quiet_zone(true)
                .module_dimensions(2, 1)
                .build();
            println!("{rendered}");
        }
        Err(e) => {
            eprintln!("(QR generation failed: {e} — use manual entry below)");
        }
    }

    println!("Manual entry:  {base32}");
    println!("Full URI:      {otpauth_uri}\n");

    // --- Prompt for verification code ---
    eprint!("Enter code from authenticator: ");
    io::stderr().flush()?;
    let mut code = String::new();
    io::stdin().lock().read_line(&mut code)?;
    let code = code.trim();

    verify_and_persist_totp(pool, user_id, &base32, code).await?;
    println!("TOTP enrolled successfully.");

    Ok(())
}

#[cfg(all(test, feature = "serve"))]
mod setup_tests {
    use super::*;

    #[test]
    fn hash_scheme_classifies_by_prefix() {
        let argon = sakka_auth::hash_password("pw").unwrap();
        assert_eq!(hash_scheme(&argon), "argon2id");
        assert_eq!(hash_scheme("$2b$12$abcdefghijklmnopqrstuv"), "bcrypt");
        assert_eq!(hash_scheme("$2a$10$abcdefghijklmnopqrstuv"), "bcrypt");
        assert_eq!(hash_scheme("$2y$10$abcdefghijklmnopqrstuv"), "bcrypt");
        assert_eq!(
            hash_scheme("*"),
            "other",
            "OIDC-only dummy has no usable password"
        );
        assert_eq!(hash_scheme(""), "other");
    }

    #[tokio::test]
    async fn test_setup_creates_admin() {
        let pool = sakka_db::test_support::pool().await;
        let uid = create_admin(&pool, "myadmin", "securepass123")
            .await
            .unwrap();
        let user = sakka_db::users::find_by_id(&pool, uid)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(user.username, "myadmin");
        assert_eq!(user.role, "admin");
        // Password must be argon2id, not plaintext
        assert!(user.password_hash.starts_with("$argon2id$"));
    }

    #[tokio::test]
    async fn test_setup_rejects_duplicate_username() {
        let pool = sakka_db::test_support::pool().await;
        create_admin(&pool, "myadmin", "securepass123")
            .await
            .unwrap();
        let err = create_admin(&pool, "myadmin", "otherpass456").await;
        assert!(err.is_err());
        let msg = err.unwrap_err().to_string();
        assert!(
            msg.contains("already taken"),
            "expected 'already taken', got: {msg}"
        );
    }

    #[tokio::test]
    async fn test_setup_rejects_short_password() {
        let pool = sakka_db::test_support::pool().await;
        let err = create_admin(&pool, "myadmin", "short").await;
        assert!(err.is_err());
    }

    #[tokio::test]
    async fn test_setup_rejects_invalid_username() {
        let pool = sakka_db::test_support::pool().await;
        let err = create_admin(&pool, "ab", "securepass123").await;
        assert!(err.is_err(), "username too short must be rejected");
    }

    #[tokio::test]
    async fn test_totp_enrollment_with_valid_code() {
        use totp_rs::{Algorithm, Secret, TOTP};

        let pool = sakka_db::test_support::pool().await;
        let uid = create_admin(&pool, "totpadmin", "securepass123")
            .await
            .unwrap();

        // Generate a known secret
        let secret_bytes = b"12345678901234567890"; // 20 bytes
        let Secret::Encoded(base32) = Secret::Raw(secret_bytes.to_vec()).to_encoded() else {
            unreachable!()
        };

        // Generate a valid code from the same secret
        let totp = TOTP::new(
            Algorithm::SHA1,
            6,
            1,
            30,
            secret_bytes.to_vec(),
            None,
            String::new(),
        )
        .unwrap();
        let valid_code = totp.generate_current().unwrap();

        // verify_and_persist_totp should succeed and persist
        let result = verify_and_persist_totp(&pool, uid, &base32, &valid_code).await;
        assert!(result.is_ok(), "valid code must succeed: {:?}", result);
        assert!(sakka_db::totp::has_totp(&pool, uid).await.unwrap());
    }

    #[tokio::test]
    async fn test_totp_enrollment_rejects_invalid_code() {
        let pool = sakka_db::test_support::pool().await;
        let uid = create_admin(&pool, "totpadmin2", "securepass123")
            .await
            .unwrap();

        let base32 = "JBSWY3DPEHPK3PXP"; // well-known test secret
        let result = verify_and_persist_totp(&pool, uid, base32, "000000").await;
        // May or may not error depending on timing, but TOTP must NOT be persisted
        // unless the code happened to be valid (astronomically unlikely)
        if result.is_err() {
            assert!(!sakka_db::totp::has_totp(&pool, uid).await.unwrap());
        }
    }

    // ── Direct ct_check_totp_cli tests ─────────────────────────────────

    #[test]
    fn test_ct_check_totp_valid_current_code() {
        use totp_rs::{Algorithm, TOTP};

        let secret = b"12345678901234567890".to_vec();
        let totp = TOTP::new(Algorithm::SHA1, 6, 1, 30, secret, None, String::new()).unwrap();
        let code = totp.generate_current().unwrap();
        assert!(
            ct_check_totp_cli(&totp, &code).unwrap(),
            "current code must be valid"
        );
    }

    #[test]
    fn test_ct_check_totp_wrong_code_rejected() {
        use totp_rs::{Algorithm, TOTP};

        let secret = b"12345678901234567890".to_vec();
        let totp = TOTP::new(Algorithm::SHA1, 6, 1, 30, secret, None, String::new()).unwrap();
        // "123456" may randomly be valid, but "AAAAAA" is never a valid 6-digit TOTP
        assert!(
            !ct_check_totp_cli(&totp, "AAAAAA").unwrap(),
            "non-digit code must be rejected"
        );
    }

    #[test]
    fn test_ct_check_totp_wrong_length_rejected() {
        use totp_rs::{Algorithm, TOTP};

        let secret = b"12345678901234567890".to_vec();
        let totp = TOTP::new(Algorithm::SHA1, 6, 1, 30, secret, None, String::new()).unwrap();
        // Wrong length codes should always fail (the length guard skips comparison)
        assert!(
            !ct_check_totp_cli(&totp, "12345").unwrap(),
            "5-digit code must be rejected"
        );
        assert!(
            !ct_check_totp_cli(&totp, "1234567").unwrap(),
            "7-digit code must be rejected"
        );
        assert!(
            !ct_check_totp_cli(&totp, "").unwrap(),
            "empty code must be rejected"
        );
    }

    #[test]
    fn test_ct_check_totp_accepts_adjacent_period() {
        use totp_rs::{Algorithm, TOTP};

        let secret = b"12345678901234567890".to_vec();
        let totp = TOTP::new(Algorithm::SHA1, 6, 1, 30, secret, None, String::new()).unwrap();

        // Generate code for previous period (simulates slight clock skew)
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let prev_period = (now / 30).saturating_sub(1);
        let prev_code = totp.generate(prev_period * 30);
        assert!(
            ct_check_totp_cli(&totp, &prev_code).unwrap(),
            "previous period code must be accepted (skew tolerance)"
        );
    }

    // ── Validation boundary tests ──────────────────────────────────────

    #[tokio::test]
    async fn test_setup_rejects_password_too_long() {
        let pool = sakka_db::test_support::pool().await;
        let long_password = "a".repeat(257);
        let err = create_admin(&pool, "myadmin", &long_password).await;
        assert!(err.is_err(), "password >256 chars must be rejected");
    }

    #[tokio::test]
    async fn test_setup_accepts_password_at_boundary() {
        let pool = sakka_db::test_support::pool().await;
        // Exactly 8 chars (minimum) should succeed
        let uid = create_admin(&pool, "minadmin", "12345678").await.unwrap();
        assert!(uid > 0);

        // Exactly 256 chars (maximum) should succeed
        let max_password = "b".repeat(256);
        let uid2 = create_admin(&pool, "maxadmin", &max_password)
            .await
            .unwrap();
        assert!(uid2 > 0);
    }

    #[tokio::test]
    async fn test_setup_rejects_username_too_long() {
        let pool = sakka_db::test_support::pool().await;
        let long_name = "a".repeat(65);
        let err = create_admin(&pool, &long_name, "securepass123").await;
        assert!(err.is_err(), "username >64 chars must be rejected");
    }

    #[tokio::test]
    async fn test_setup_rejects_username_special_chars() {
        let pool = sakka_db::test_support::pool().await;
        for name in ["has space", "has@at", "has/slash", "has.dot", "café"] {
            let err = create_admin(&pool, name, "securepass123").await;
            assert!(
                err.is_err(),
                "username '{name}' with special chars must be rejected"
            );
        }
    }

    #[tokio::test]
    async fn test_setup_accepts_valid_username_chars() {
        let pool = sakka_db::test_support::pool().await;
        // Underscore and hyphen are allowed alongside alphanumeric
        create_admin(&pool, "my_admin", "securepass123")
            .await
            .unwrap();
        create_admin(&pool, "my-admin", "securepass123")
            .await
            .unwrap();
        create_admin(&pool, "Admin123", "securepass123")
            .await
            .unwrap();
    }
}
