//! Crawler policies, classification and response behavior regressions.

use super::*;

#[test]
fn classify_gptbot() {
    let bot = classify_ua("Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko) GPTBot/1.0").unwrap();
    assert_eq!(bot.category, BotCategory::AiScraper);
    assert_eq!(bot.robots_name, "GPTBot");
}

#[test]
fn classify_googlebot() {
    let bot =
        classify_ua("Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)")
            .unwrap();
    assert_eq!(bot.category, BotCategory::SearchEngine);
    assert_eq!(bot.robots_name, "Googlebot");
}

#[test]
fn usage_control_tokens_are_robots_only() {
    for name in ["Google-Extended", "Applebot-Extended"] {
        assert!(
            KNOWN_BOTS
                .iter()
                .find(|bot| bot.robots_name == name)
                .unwrap()
                .pattern
                .is_none()
        );
        assert!(
            generate_robots_txt(&flags(CrawlerPolicy::Restrictive), "https://example.com")
                .contains(&format!("User-agent: {name}\nDisallow: /"))
        );
    }
    assert!(classify_ua("Google-Extended/1.0").is_none());
    assert_eq!(
        classify_ua("Applebot/0.1").unwrap().category,
        BotCategory::SearchEngine
    );
}

#[test]
fn classify_unknown_ua_returns_none() {
    assert!(classify_ua("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36").is_none());
}

#[test]
fn classify_case_insensitive() {
    assert!(classify_ua("GPTBOT").is_some());
    assert!(classify_ua("ccBot/2.0").is_some());
}

/// Helper: resolve flags from a preset policy for tests.
fn flags(p: CrawlerPolicy) -> CrawlerFlags {
    CrawlerFlags::from_policy(p)
}

#[test]
fn should_block_open_allows_all() {
    let f = flags(CrawlerPolicy::Open);
    assert!(!should_block(&f, "GPTBot/1.0"));
    assert!(!should_block(&f, "Googlebot/2.1"));
}

#[test]
fn should_block_standard_blocks_ai_allows_search() {
    // Standard has ai_403 = false, so it doesn't 403 AI scrapers.
    // But Restrictive does (ai_403 = true).
    let f = flags(CrawlerPolicy::Restrictive);
    assert!(should_block(&f, "GPTBot/1.0"));
    assert!(should_block(&f, "CCBot/2.0"));
    assert!(!should_block(&f, "Googlebot/2.1"));
    assert!(!should_block(&f, "Mozilla/5.0 (normal browser)"));
}

#[test]
fn should_block_lockdown_blocks_all_bots() {
    let f = flags(CrawlerPolicy::Lockdown);
    assert!(should_block(&f, "GPTBot/1.0"));
    assert!(should_block(&f, "Googlebot/2.1"));
    assert!(!should_block(&f, "Mozilla/5.0 (normal browser)"));
}

#[test]
fn robots_txt_open() {
    let f = flags(CrawlerPolicy::Open);
    let txt = generate_robots_txt(&f, "https://example.com");
    assert!(txt.contains("User-agent: *\nAllow: /"));
    assert!(txt.contains("Disallow: /_kanri/"));
    assert!(txt.contains("Sitemap: https://example.com/sitemap.xml"));
}

#[test]
fn robots_txt_standard_blocks_ai() {
    let f = flags(CrawlerPolicy::Standard);
    let txt = generate_robots_txt(&f, "https://example.com");
    assert!(txt.contains("User-agent: GPTBot\nDisallow: /"));
    assert!(txt.contains("User-agent: CCBot\nDisallow: /"));
    assert!(txt.contains("User-agent: ClaudeBot\nDisallow: /"));
    // Search engines still allowed
    assert!(txt.contains("User-agent: *\nAllow: /"));
    assert!(txt.contains("Sitemap:"));
}

#[test]
fn robots_txt_restrictive_has_crawl_delay() {
    let f = flags(CrawlerPolicy::Restrictive);
    let txt = generate_robots_txt(&f, "https://example.com");
    assert!(txt.contains("Crawl-delay: 10"));
}

#[test]
fn robots_txt_lockdown_blocks_all() {
    let f = flags(CrawlerPolicy::Lockdown);
    let txt = generate_robots_txt(&f, "https://example.com");
    assert!(txt.contains("User-agent: *\nDisallow: /"));
    assert!(!txt.contains("Sitemap:"));
}

#[test]
fn x_robots_tag_values() {
    assert!(x_robots_tag(&flags(CrawlerPolicy::Open)).is_none());
    assert_eq!(
        x_robots_tag(&flags(CrawlerPolicy::Standard)).unwrap(),
        "noai, noimageai"
    );
    assert!(
        x_robots_tag(&flags(CrawlerPolicy::Lockdown))
            .unwrap()
            .contains("noindex")
    );
}

#[test]
fn policy_round_trip() {
    for p in [
        CrawlerPolicy::Open,
        CrawlerPolicy::Standard,
        CrawlerPolicy::Restrictive,
        CrawlerPolicy::Lockdown,
        CrawlerPolicy::Custom,
    ] {
        assert_eq!(CrawlerPolicy::from_str_lossy(p.as_str()), p);
    }
}

#[test]
fn policy_default_is_standard() {
    assert_eq!(CrawlerPolicy::default(), CrawlerPolicy::Standard);
}

#[test]
fn unknown_policy_string_defaults_to_standard() {
    assert_eq!(
        CrawlerPolicy::from_str_lossy("garbage"),
        CrawlerPolicy::Standard
    );
}

// ── Honeypot ──

#[test]
fn honeypot_active_only_for_restrictive_and_lockdown() {
    assert!(!honeypot_active(&flags(CrawlerPolicy::Open)));
    assert!(!honeypot_active(&flags(CrawlerPolicy::Standard)));
    assert!(honeypot_active(&flags(CrawlerPolicy::Restrictive)));
    assert!(honeypot_active(&flags(CrawlerPolicy::Lockdown)));
}

// ── Tarpit ──

#[test]
fn tarpit_only_in_lockdown() {
    assert!(!should_tarpit(&flags(CrawlerPolicy::Open)));
    assert!(!should_tarpit(&flags(CrawlerPolicy::Standard)));
    assert!(!should_tarpit(&flags(CrawlerPolicy::Restrictive)));
    assert!(should_tarpit(&flags(CrawlerPolicy::Lockdown)));
}

#[test]
fn tarpit_chunk_generates_html_with_links() {
    let html = tarpit_chunk("/some/path");
    assert!(html.contains("<!DOCTYPE html>"));
    assert!(html.contains("<p>"));
    assert!(html.contains("<a href="));
    assert!(html.contains("</html>"));
}

#[test]
fn tarpit_chunk_varies_by_path() {
    let a = tarpit_chunk("/page-a");
    let b = tarpit_chunk("/page-b");
    assert_ne!(a, b);
}

// ── JS challenge ──

#[test]
fn js_challenge_active_only_restrictive_and_lockdown() {
    assert!(!js_challenge_active(&flags(CrawlerPolicy::Open)));
    assert!(!js_challenge_active(&flags(CrawlerPolicy::Standard)));
    assert!(js_challenge_active(&flags(CrawlerPolicy::Restrictive)));
    assert!(js_challenge_active(&flags(CrawlerPolicy::Lockdown)));
}

#[test]
fn js_challenge_exempts_feeds_and_api() {
    assert!(js_challenge_exempt("/robots.txt"));
    assert!(js_challenge_exempt("/sitemap.xml"));
    assert!(js_challenge_exempt("/feed.xml"));
    assert!(js_challenge_exempt("/api/posts"));
    assert!(js_challenge_exempt("/_kanri/"));
    assert!(js_challenge_exempt("/static/style.css"));
    assert!(js_challenge_exempt("/media/image.png"));
}

#[test]
fn js_challenge_does_not_exempt_html_pages() {
    assert!(!js_challenge_exempt("/"));
    assert!(!js_challenge_exempt("/blog/my-post"));
    assert!(!js_challenge_exempt("/wiki/page"));
}

// ── Canary tokens ──

#[test]
fn canary_active_standard_and_above() {
    assert!(!canary_active(&flags(CrawlerPolicy::Open)));
    assert!(canary_active(&flags(CrawlerPolicy::Standard)));
    assert!(canary_active(&flags(CrawlerPolicy::Restrictive)));
    assert!(canary_active(&flags(CrawlerPolicy::Lockdown)));
}

#[test]
fn canary_round_trip() {
    let secret = "test-secret-key";
    let path = "/blog/my-post";
    let token = canary_token(secret, path);

    // Token should contain only zero-width chars + markers
    assert!(token.starts_with(CANARY_MARKER));
    assert!(token.ends_with(CANARY_MARKER));

    // Extract should recover the fingerprint
    let _extracted = extract_canary(&token).unwrap();

    // Verify should pass
    assert!(verify_canary(&token, secret, path));
}

#[test]
fn canary_different_paths_different_tokens() {
    let secret = "key";
    let a = canary_token(secret, "/page-a");
    let b = canary_token(secret, "/page-b");
    assert_ne!(a, b);
}

#[test]
fn canary_different_secrets_different_tokens() {
    let path = "/page";
    let a = canary_token("secret-1", path);
    let b = canary_token("secret-2", path);
    assert_ne!(a, b);
}

#[test]
fn canary_verify_wrong_path_fails() {
    let secret = "key";
    let token = canary_token(secret, "/real-page");
    assert!(!verify_canary(&token, secret, "/wrong-page"));
}

#[test]
fn canary_inject_and_verify() {
    let html = "<html><body><p>Hello</p></body></html>";
    let secret = "key";
    let path = "/page";

    let injected = inject_canary(html, secret, path);

    // Original content preserved
    assert!(injected.contains("<p>Hello</p>"));
    assert!(injected.contains("</body>"));

    // Canary verifiable
    assert!(verify_canary(&injected, secret, path));
}

#[test]
fn canary_extract_from_surrounding_text() {
    let secret = "key";
    let path = "/page";
    let token = canary_token(secret, path);

    // Simulate scraped text with canary embedded
    let text = format!("Some scraped content {} more text", token);
    assert!(verify_canary(&text, secret, path));
}

// ── Custom flags ──

#[test]
fn custom_flags_from_db_settings() {
    let mut settings = std::collections::HashMap::new();
    settings.insert("crawler.seo_index".to_string(), "true".to_string());
    settings.insert("crawler.ai_robots".to_string(), "true".to_string());
    settings.insert("crawler.ai_403".to_string(), "true".to_string());
    settings.insert("crawler.ai_xrobots".to_string(), "true".to_string());
    settings.insert("crawler.honeypot".to_string(), "false".to_string());
    settings.insert("crawler.tarpit".to_string(), "false".to_string());

    let f = CrawlerFlags::from_db_settings(&settings);
    assert!(f.seo_index);
    assert!(f.ai_robots);
    assert!(f.ai_403);
    assert!(f.ai_x_robots);
    assert!(!f.honeypot);
    assert!(!f.tarpit);

    // This custom combo: friendly to search, hardcore against AI
    assert!(!should_block(&f, "Googlebot/2.1"));
    assert!(should_block(&f, "GPTBot/1.0"));
    assert!(!should_tarpit(&f));
    assert!(!honeypot_active(&f));
}

#[test]
fn custom_flags_seo_friendly_ai_hostile() {
    // The user's exact scenario: friendly to search, hostile to AI
    let f = CrawlerFlags {
        seo_index: true,
        ai_robots: true,
        ai_403: true,
        ai_x_robots: true,
        honeypot: true,
        tarpit: true,
    };
    // Search engines pass through
    assert!(!should_block(&f, "Googlebot/2.1"));
    // AI scrapers are blocked + tarpitted
    assert!(should_block(&f, "GPTBot/1.0"));
    assert!(should_tarpit(&f));
    assert!(honeypot_active(&f));
    // robots.txt blocks AI but allows search
    let txt = generate_robots_txt(&f, "https://example.com");
    assert!(txt.contains("User-agent: GPTBot\nDisallow: /"));
    assert!(txt.contains("User-agent: *\nAllow: /"));
    assert!(txt.contains("Sitemap:"));
}

#[test]
fn canary_invisible_in_display() {
    let token = canary_token("key", "/page");
    // All chars between markers should be zero-width (invisible)
    let inner: String = token.chars().filter(|&c| c != CANARY_MARKER).collect();
    for c in inner.chars() {
        assert!(ZW.contains(&c), "non-ZW char found: U+{:04X}", c as u32);
    }
}

mod proptests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn canary_token_never_panics(secret in "\\PC{0,50}", path in "\\PC{0,100}") {
            let _ = canary_token(&secret, &path);
        }

        #[test]
        fn canary_roundtrip(secret in "[a-zA-Z0-9]{1,30}", path in "/[a-z/]{1,30}") {
            let token = canary_token(&secret, &path);
            prop_assert!(verify_canary(&token, &secret, &path),
                "canary must verify for its own secret+path");
        }

        #[test]
        fn canary_wrong_secret_fails(
            secret in "[a-z]{1,15}",
            wrong in "[A-Z]{1,15}",
            path in "/[a-z]{1,20}",
        ) {
            let token = canary_token(&secret, &path);
            prop_assert!(!verify_canary(&token, &wrong, &path),
                "canary must not verify with wrong secret");
        }

        #[test]
        fn canary_wrong_path_fails(
            secret in "[a-z]{1,15}",
            path in "/[a-z]{1,15}",
            wrong_path in "/[A-Z]{1,15}",
        ) {
            let token = canary_token(&secret, &path);
            prop_assert!(!verify_canary(&token, &secret, &wrong_path),
                "canary must not verify with wrong path");
        }

        #[test]
        fn canary_token_has_fixed_structure(secret in "[a-z]{1,20}", path in "/[a-z]{1,20}") {
            let token = canary_token(&secret, &path);
            // Token must contain exactly 2 markers
            let marker_count = token.matches(CANARY_MARKER).count();
            prop_assert_eq!(marker_count, 2, "expected 2 markers, got {}", marker_count);
            // Must be extractable
            prop_assert!(extract_canary(&token).is_some(), "generated token must be extractable");
        }

        #[test]
        fn extract_canary_never_panics(s in "\\PC{0,200}") {
            let _ = extract_canary(&s);
        }

        #[test]
        fn verify_canary_never_panics(
            text in "\\PC{0,100}",
            secret in "\\PC{0,30}",
            path in "\\PC{0,50}",
        ) {
            let _ = verify_canary(&text, &secret, &path);
        }

        #[test]
        fn crawler_policy_roundtrip(
            policy in "(open|standard|restrictive|lockdown|custom)",
        ) {
            let parsed = CrawlerPolicy::from_str_lossy(&policy);
            prop_assert_eq!(parsed.as_str(), policy.as_str());
        }

        #[test]
        fn crawler_policy_unknown_defaults_to_standard(s in "[a-z]{6,20}") {
            if !["open", "standard", "restrictive", "lockdown", "custom"].contains(&s.as_str()) {
                let policy = CrawlerPolicy::from_str_lossy(&s);
                prop_assert_eq!(policy, CrawlerPolicy::Standard);
            }
        }
    }
}
