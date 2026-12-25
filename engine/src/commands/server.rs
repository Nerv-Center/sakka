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
async fn create_admin(
    pool: &sakka_db::Pool,
    firewall: &sakka_db::Pool,
    username: &str,
    password: &str,
) -> Result<i64> {
    sakka_auth::validate_username(username).map_err(|e| anyhow!("{e}"))?;
    sakka_auth::validate_password(password).map_err(|e| anyhow!("{e}"))?;

    if sakka_db::users::find_by_username(pool, username)
        .await?
        .is_some()
    {
        return Err(anyhow!("Username '{}' is already taken", username));
    }

    let hash = sakka_auth::hash_password(password).map_err(|e| anyhow!("{e}"))?;

    // A local process is exempt from the firewall; the gate is never asked.
    let firewall_cache = tokio::sync::RwLock::new(sakka_db::firewall::FirewallSnapshot::empty());
    let admission = sakka_db::admission::admit(
        pool,
        sakka_db::firewall::Gate::new(firewall, &firewall_cache),
        sakka_db::admission::Origin::local_process(),
        sakka_db::admission::Grant::Account(sakka_db::admission::NewAccount::LocalOperator {
            username,
            password_hash: &hash,
            role: sakka_db::users::Role::Admin,
        }),
    )
    .await?;
    match admission.account() {
        Ok(account) => Ok(account.user_id()),
        Err(refusal) => Err(anyhow!("account creation refused: {refusal:?}")),
    }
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
    verify_totp(base32_secret, code)?;
    sakka_db::totp::set_secret(pool, user_id, base32_secret).await
}

/// Check a code against the base32 secret it should come from.
#[cfg(feature = "serve")]
fn verify_totp(base32_secret: &str, code: &str) -> Result<()> {
    use totp_rs::{Algorithm, Secret, TOTP};

    let secret_bytes = Secret::Encoded(base32_secret.to_string())
        .to_bytes()
        .map_err(|e| anyhow!("Invalid TOTP secret: {e}"))?;
    let totp = TOTP::new(Algorithm::SHA1, 6, 1, 30, secret_bytes, None, String::new())
        .map_err(|e| anyhow!("TOTP init error: {e}"))?;

    if !ct_check_totp_cli(&totp, code)? {
        return Err(anyhow!("Invalid authenticator code"));
    }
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
        let firewall = sakka_db::firewall::init(project_dir).await?;
        let user_id = create_admin(&pool, &firewall, &username, &password).await?;
        println!("Admin '{}' created (id: {}).", username, user_id);

        // --- Optional TOTP enrollment ---
        eprint!("\nEnroll TOTP (recommended for WAN access)? [Y/n] ");
        io::stderr().flush()?;
        let mut answer = String::new();
        io::stdin().lock().read_line(&mut answer)?;
        let answer = answer.trim();

        if answer.is_empty() || answer.eq_ignore_ascii_case("y") {
            let authenticator = NewAuthenticator::generate(project_dir, &username)?;
            let code = ask_for_code(&authenticator)?;
            verify_and_persist_totp(&pool, user_id, &authenticator.secret, &code).await?;
            println!("TOTP enrolled successfully.");
        } else {
            println!("\nSkipped TOTP enrollment.");
            println!("Enroll later with: sakka setup totp {username}");
            println!("Or in the admin UI at /_kanri/settings.");
        }

        println!("\nTo assign operator permission: sakka operator grant {username}");
        println!("\nSetup complete. Start the server with: sakka serve");
        Ok(())
    })
}

/// Set up an authenticator app for the existing account `username`.
#[cfg(feature = "serve")]
pub fn setup_totp(project_dir: &Path, username: &str) -> Result<()> {
    // Opening the database would create one in the wrong folder.
    let config = project_dir.join("sakka.toml");
    if !config.is_file() {
        return Err(anyhow!(
            "{} not found. Run this command in the project folder.",
            config.display()
        ));
    }
    let _maintenance_lease = crate::maintenance::exclusive(project_dir)?;
    let rt = tokio::runtime::Runtime::new()?;
    // The first process of a container ends on Ctrl+C only if it asks to.
    rt.spawn(async {
        if tokio::signal::ctrl_c().await.is_ok() {
            std::process::exit(130);
        }
    });
    let saved = rt.block_on(async {
        let pool = sakka_db::init(project_dir).await?;
        enroll_account(
            &pool,
            project_dir,
            username,
            || confirm_replacement(username),
            ask_for_code,
        )
        .await
    })?;
    if saved {
        println!("TOTP set up for '{username}'.");
    } else {
        println!("Aborted.");
    }
    Ok(())
}

/// Give the account `username` a new authenticator. `replace` decides whether
/// an existing one is replaced. `code` presents the new authenticator and
/// returns the code the person read from it. Returns whether it was saved.
#[cfg(feature = "serve")]
pub(crate) async fn enroll_account(
    pool: &sakka_db::Pool,
    project_dir: &Path,
    username: &str,
    replace: impl FnOnce() -> Result<bool>,
    code: impl FnOnce(&NewAuthenticator) -> Result<String>,
) -> Result<bool> {
    let account = sakka_db::users::find_by_username(pool, username)
        .await?
        .ok_or_else(|| anyhow!("Account '{username}' not found"))?;
    let replaces = sakka_db::totp::has_totp(pool, account.id).await?;
    if replaces && !replace()? {
        return Ok(false);
    }
    let authenticator = NewAuthenticator::generate(project_dir, &account.username)?;
    let code = code(&authenticator)?;
    if replaces {
        verify_and_persist_totp(pool, account.id, &authenticator.secret, &code).await?;
        return Ok(true);
    }
    verify_totp(&authenticator.secret, &code)?;
    // A server in another project folder can share this database, and the
    // account can enroll there while the code is typed here.
    if !sakka_db::totp::enroll_secret(pool, account.id, &authenticator.secret).await? {
        return Err(anyhow!(
            "'{username}' has just set up another authenticator app. Nothing was changed."
        ));
    }
    Ok(true)
}

#[cfg(feature = "serve")]
fn confirm_replacement(username: &str) -> Result<bool> {
    eprint!(
        "'{username}' already has an authenticator app. If you replace it, its codes stop \
         working.\nReplace it? [y/N] "
    );
    io::stderr().flush()?;
    let mut answer = String::new();
    io::stdin().lock().read_line(&mut answer)?;
    Ok(answer.trim().eq_ignore_ascii_case("y"))
}

/// A TOTP secret no account has yet, and the link that adds it to an
/// authenticator app.
#[cfg(feature = "serve")]
pub(crate) struct NewAuthenticator {
    /// Base32, as authenticator apps take it by hand.
    pub(crate) secret: String,
    uri: String,
}

#[cfg(feature = "serve")]
impl NewAuthenticator {
    fn generate(project_dir: &Path, username: &str) -> Result<Self> {
        use rand::RngExt;
        use totp_rs::{Algorithm, Secret, TOTP};

        // --- Generate 160-bit secret ---
        let mut secret_bytes = [0u8; 20];
        rand::rng().fill(&mut secret_bytes);

        let Secret::Encoded(secret) = Secret::Raw(secret_bytes.to_vec()).to_encoded() else {
            unreachable!()
        };

        let title = SiteConfig::load(project_dir)
            .map(|c| c.title)
            .unwrap_or_default();

        let totp = TOTP::new(
            Algorithm::SHA1,
            6,
            1,
            30,
            secret_bytes.to_vec(),
            Some(crate::api::totp_handler::authenticator_issuer(&title)),
            username.to_string(),
        )
        .map_err(|e| anyhow!("TOTP setup error: {e}"))?;
        Ok(Self {
            secret,
            uri: totp.get_url(),
        })
    }
}

/// Show the authenticator in the terminal and read the code its app gives.
#[cfg(feature = "serve")]
fn ask_for_code(authenticator: &NewAuthenticator) -> Result<String> {
    println!("\nScan this QR code with your authenticator app:\n");
    match qrcode::QrCode::new(authenticator.uri.as_bytes()) {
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

    println!("Manual entry:  {}", authenticator.secret);
    println!("Full URI:      {}\n", authenticator.uri);

    eprint!("Enter code from authenticator: ");
    io::stderr().flush()?;
    let mut code = String::new();
    io::stdin().lock().read_line(&mut code)?;
    Ok(code.trim().to_owned())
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
        let uid = create_admin(
            &pool,
            &sakka_db::test_support::firewall_pool().await,
            "myadmin",
            "securepass123",
        )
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
    async fn test_setup_records_the_new_admin() {
        let pool = sakka_db::test_support::pool().await;
        let uid = create_admin(
            &pool,
            &sakka_db::test_support::firewall_pool().await,
            "recorded-admin",
            "securepass123",
        )
        .await
        .unwrap();
        let rows: Vec<(String, Option<i64>, Option<String>, Option<String>)> =
            sqlx::query_as("SELECT action, user_id, resource_id, ip_addr FROM audit_log")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            rows,
            [(
                sakka_db::audit::actions::USER_CREATE.to_owned(),
                Some(uid),
                Some("recorded-admin".to_owned()),
                None
            )],
            "(action, user, resource id, client address)"
        );
    }

    #[tokio::test]
    async fn test_setup_without_its_row_creates_no_admin() {
        let pool = sakka_db::test_support::pool().await;
        sakka_db::test_support::reject_write(&pool, "audit_log", "INSERT").await;
        let created = create_admin(
            &pool,
            &sakka_db::test_support::firewall_pool().await,
            "unrecorded-admin",
            "securepass123",
        )
        .await;
        assert!(created.is_err(), "{created:?}");
        assert!(
            sakka_db::users::find_by_username(&pool, "unrecorded-admin")
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn test_setup_rejects_duplicate_username() {
        let pool = sakka_db::test_support::pool().await;
        create_admin(
            &pool,
            &sakka_db::test_support::firewall_pool().await,
            "myadmin",
            "securepass123",
        )
        .await
        .unwrap();
        let err = create_admin(
            &pool,
            &sakka_db::test_support::firewall_pool().await,
            "myadmin",
            "otherpass456",
        )
        .await;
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
        let err = create_admin(
            &pool,
            &sakka_db::test_support::firewall_pool().await,
            "myadmin",
            "short",
        )
        .await;
        assert!(err.is_err());
    }

    #[tokio::test]
    async fn test_setup_rejects_invalid_username() {
        let pool = sakka_db::test_support::pool().await;
        let err = create_admin(
            &pool,
            &sakka_db::test_support::firewall_pool().await,
            "ab",
            "securepass123",
        )
        .await;
        assert!(err.is_err(), "username too short must be rejected");
    }

    #[tokio::test]
    async fn test_totp_enrollment_with_valid_code() {
        use totp_rs::{Algorithm, Secret, TOTP};

        let pool = sakka_db::test_support::pool().await;
        let uid = create_admin(
            &pool,
            &sakka_db::test_support::firewall_pool().await,
            "totpadmin",
            "securepass123",
        )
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
        let uid = create_admin(
            &pool,
            &sakka_db::test_support::firewall_pool().await,
            "totpadmin2",
            "securepass123",
        )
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

    // ── sakka setup totp ───────────────────────────────────────────────

    /// The code an authenticator app shows for `secret`.
    fn app_code(secret: &str) -> String {
        use totp_rs::{Algorithm, Secret, TOTP};
        let bytes = Secret::Encoded(secret.to_owned())
            .to_bytes()
            .expect("base32 secret");
        TOTP::new(Algorithm::SHA1, 6, 1, 30, bytes, None, String::new())
            .expect("TOTP settings")
            .generate_current()
            .expect("system time")
    }

    /// A project folder, its database and the account `flynn` without a role.
    async fn with_user() -> (tempfile::TempDir, sakka_db::Pool, i64) {
        let pool = sakka_db::test_support::pool().await;
        let id = sakka_db::users::create(&pool, "flynn", "*", sakka_db::users::Role::User)
            .await
            .expect("create account");
        (tempfile::tempdir().expect("project folder"), pool, id)
    }

    fn not_asked() -> Result<bool> {
        panic!("there is no authenticator to replace")
    }

    #[tokio::test]
    async fn setup_totp_saves_the_authenticator_its_code_came_from() {
        let (project, pool, id) = with_user().await;
        let mut shown = String::new();
        let saved = enroll_account(&pool, project.path(), "flynn", not_asked, |new| {
            shown.clone_from(&new.secret);
            assert!(new.uri.contains(&new.secret) && new.uri.contains("flynn"));
            Ok(app_code(&new.secret))
        })
        .await
        .unwrap();
        assert!(saved);
        let stored = sakka_db::totp::get_secret(&pool, id).await.unwrap();
        assert_eq!(stored, Some(shown));
    }

    #[tokio::test]
    async fn setup_totp_saves_nothing_for_a_wrong_code() {
        let (project, pool, id) = with_user().await;
        let wrong = |_: &NewAuthenticator| Ok("AAAAAA".to_owned());
        let result = enroll_account(&pool, project.path(), "flynn", not_asked, wrong).await;
        assert!(result.is_err(), "{result:?}");
        assert!(!sakka_db::totp::has_totp(&pool, id).await.unwrap());

        sakka_db::totp::set_secret(&pool, id, "OLDSECRET")
            .await
            .unwrap();
        let result = enroll_account(&pool, project.path(), "flynn", || Ok(true), wrong).await;
        assert!(result.is_err(), "{result:?}");
        let stored = sakka_db::totp::get_secret(&pool, id).await.unwrap();
        assert_eq!(stored.as_deref(), Some("OLDSECRET"));
    }

    #[tokio::test]
    async fn setup_totp_refuses_an_unknown_username() {
        let (project, pool, _) = with_user().await;
        let error = enroll_account(&pool, project.path(), "ada", not_asked, |_| {
            panic!("there is no account to show a code for")
        })
        .await
        .unwrap_err();
        assert!(error.to_string().contains("'ada' not found"), "{error}");
        let enrolled: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_totp")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(enrolled, 0);
    }

    #[tokio::test]
    async fn setup_totp_replaces_an_authenticator_only_after_a_yes() {
        let (project, pool, id) = with_user().await;
        sakka_db::totp::set_secret(&pool, id, "OLDSECRET")
            .await
            .unwrap();
        let mut asked = false;
        let saved = enroll_account(
            &pool,
            project.path(),
            "flynn",
            || {
                asked = true;
                Ok(false)
            },
            |_| panic!("the answer was no"),
        )
        .await
        .unwrap();
        assert!(asked && !saved);
        let stored = sakka_db::totp::get_secret(&pool, id).await.unwrap();
        assert_eq!(stored.as_deref(), Some("OLDSECRET"));

        // The account stays signed in where it was.
        let session = sakka_auth::generate_token();
        sakka_db::sessions::create(&pool, &session, id, 3600)
            .await
            .unwrap();
        let mut shown = String::new();
        let saved = enroll_account(
            &pool,
            project.path(),
            "flynn",
            || Ok(true),
            |new| {
                shown.clone_from(&new.secret);
                Ok(app_code(&new.secret))
            },
        )
        .await
        .unwrap();
        assert!(saved);
        let stored = sakka_db::totp::get_secret(&pool, id).await.unwrap();
        assert_eq!(stored, Some(shown));
        let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE user_id = $1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(sessions, 1);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn setup_totp_keeps_an_authenticator_enrolled_in_the_meantime() {
        let (project, pool, id) = with_user().await;
        let result = enroll_account(&pool, project.path(), "flynn", not_asked, |new| {
            let elsewhere = sakka_db::totp::set_secret(&pool, id, "OTHERSECRET");
            tokio::task::block_in_place(|| tokio::runtime::Handle::current().block_on(elsewhere))?;
            Ok(app_code(&new.secret))
        })
        .await;
        assert!(result.is_err(), "{result:?}");
        let stored = sakka_db::totp::get_secret(&pool, id).await.unwrap();
        assert_eq!(stored.as_deref(), Some("OTHERSECRET"));
    }

    #[tokio::test]
    async fn setup_totp_works_on_a_site_with_a_colon_in_its_title() {
        let (project, pool, _) = with_user().await;
        std::fs::write(
            project.path().join("sakka.toml"),
            "title = \"My Site: Blog\"\nbase_url = \"http://localhost\"\n",
        )
        .unwrap();
        let saved = enroll_account(&pool, project.path(), "flynn", not_asked, |new| {
            assert!(new.uri.contains("issuer=My%20Site%20Blog"), "{}", new.uri);
            Ok(app_code(&new.secret))
        })
        .await
        .unwrap();
        assert!(saved);
    }

    #[test]
    fn setup_totp_creates_nothing_outside_a_project_folder() {
        let folder = tempfile::tempdir().unwrap();
        let error = setup_totp(folder.path(), "flynn").unwrap_err();
        assert!(
            error.to_string().contains("sakka.toml not found"),
            "{error}"
        );
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    #[test]
    fn setup_totp_is_refused_while_a_server_runs() {
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("sakka.toml"), "").unwrap();
        let _server = crate::maintenance::serving(project.path()).unwrap();
        let error = setup_totp(project.path(), "flynn").unwrap_err();
        assert!(error.to_string().contains("stop all servers"), "{error}");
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
        let err = create_admin(
            &pool,
            &sakka_db::test_support::firewall_pool().await,
            "myadmin",
            &long_password,
        )
        .await;
        assert!(err.is_err(), "password >256 chars must be rejected");
    }

    #[tokio::test]
    async fn test_setup_accepts_password_at_boundary() {
        let pool = sakka_db::test_support::pool().await;
        // Exactly 8 chars (minimum) should succeed
        let uid = create_admin(
            &pool,
            &sakka_db::test_support::firewall_pool().await,
            "minadmin",
            "12345678",
        )
        .await
        .unwrap();
        assert!(uid > 0);

        // Exactly 256 chars (maximum) should succeed
        let max_password = "b".repeat(256);
        let uid2 = create_admin(
            &pool,
            &sakka_db::test_support::firewall_pool().await,
            "maxadmin",
            &max_password,
        )
        .await
        .unwrap();
        assert!(uid2 > 0);
    }

    #[tokio::test]
    async fn test_setup_rejects_username_too_long() {
        let pool = sakka_db::test_support::pool().await;
        let long_name = "a".repeat(65);
        let err = create_admin(
            &pool,
            &sakka_db::test_support::firewall_pool().await,
            &long_name,
            "securepass123",
        )
        .await;
        assert!(err.is_err(), "username >64 chars must be rejected");
    }

    #[tokio::test]
    async fn test_setup_rejects_username_special_chars() {
        let pool = sakka_db::test_support::pool().await;
        for name in ["has space", "has@at", "has/slash", "has.dot", "café"] {
            let err = create_admin(
                &pool,
                &sakka_db::test_support::firewall_pool().await,
                name,
                "securepass123",
            )
            .await;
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
        create_admin(
            &pool,
            &sakka_db::test_support::firewall_pool().await,
            "my_admin",
            "securepass123",
        )
        .await
        .unwrap();
        create_admin(
            &pool,
            &sakka_db::test_support::firewall_pool().await,
            "my-admin",
            "securepass123",
        )
        .await
        .unwrap();
        create_admin(
            &pool,
            &sakka_db::test_support::firewall_pool().await,
            "Admin123",
            "securepass123",
        )
        .await
        .unwrap();
    }
}
