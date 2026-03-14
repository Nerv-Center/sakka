//! Known bot/crawler User-Agent patterns and crawler policy logic.
//!
//! Used by:
//! - Dynamic `robots.txt` generation
//! - `X-Robots-Tag` header injection
//! - Bot UA detection middleware (block / tarpit)
//! - Honeypot trap (invisible link → auto-ban)
//! - Tarpit (slow-drip garbage for Lockdown mode)

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The honeypot trap path. Injected as an invisible link in public pages.
/// Any client that requests this is confirmed to be a bot (humans can't see it).
pub const HONEYPOT_PATH: &str = "/.well-known/traffic-advice";

// ---------------------------------------------------------------------------
// Canary tokens
// ---------------------------------------------------------------------------

/// Whether canary tokens should be embedded in rendered pages.
/// Active on Standard and above — passive, invisible, zero performance cost.
pub fn canary_active(policy: CrawlerPolicy) -> bool {
    !matches!(policy, CrawlerPolicy::Open)
}

/// Zero-width characters used as a 2-bit alphabet for encoding canary tokens.
///   00 = U+200B (zero-width space)
///   01 = U+200C (zero-width non-joiner)
///   10 = U+200D (zero-width joiner)
///   11 = U+FEFF (zero-width no-break space / BOM)
const ZW: [char; 4] = ['\u{200B}', '\u{200C}', '\u{200D}', '\u{FEFF}'];

/// Start/end markers for canary token sequences.
/// U+2060 (word joiner) — unlikely to appear naturally in content.
const CANARY_MARKER: char = '\u{2060}';

/// Generate a canary token for the given page path.
///
/// Uses HMAC-like construction: SHA256(secret || path). The first 8 bytes
/// are encoded as 32 zero-width characters wrapped in marker chars.
///
/// The `secret` should be a site-specific key stored in the DB settings.
pub fn canary_token(secret: &str, page_path: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(secret.as_bytes());
    hasher.update(b"|");
    hasher.update(page_path.as_bytes());
    let hash = hasher.finalize();

    // Take first 8 bytes = 64 bits = 32 two-bit pairs
    let mut out = String::with_capacity(34); // marker + 32 ZW chars + marker
    out.push(CANARY_MARKER);
    for &byte in &hash[..8] {
        // Encode each byte as 4 two-bit pairs (MSB first)
        out.push(ZW[((byte >> 6) & 0x3) as usize]);
        out.push(ZW[((byte >> 4) & 0x3) as usize]);
        out.push(ZW[((byte >> 2) & 0x3) as usize]);
        out.push(ZW[(byte & 0x3) as usize]);
    }
    out.push(CANARY_MARKER);
    out
}

/// Inject a canary token into HTML content before `</body>`.
/// Returns the modified HTML, or the original if `</body>` is not found.
pub fn inject_canary(html: &str, secret: &str, page_path: &str) -> String {
    let token = canary_token(secret, page_path);
    // Wrap in a zero-size span for extra safety (some HTML processors strip bare text nodes)
    let tag = format!(r#"<span aria-hidden="true" style="font-size:0">{}</span>"#, token);

    if let Some(pos) = html.rfind("</body>") {
        let mut out = String::with_capacity(html.len() + tag.len());
        out.push_str(&html[..pos]);
        out.push_str(&tag);
        out.push_str(&html[pos..]);
        out
    } else {
        html.to_string()
    }
}

/// Extract the canary fingerprint bytes from text containing zero-width chars.
/// Returns the 8-byte fingerprint if found, or None.
pub fn extract_canary(text: &str) -> Option<[u8; 8]> {
    // Find the marker pair
    let start = text.find(CANARY_MARKER)?;
    let rest = &text[start + CANARY_MARKER.len_utf8()..];
    let end = rest.find(CANARY_MARKER)?;
    let zw_seq = &rest[..end];

    // Decode zero-width chars back to bytes
    let chars: Vec<char> = zw_seq.chars().collect();
    if chars.len() != 32 {
        return None;
    }

    let mut bytes = [0u8; 8];
    for (i, chunk) in chars.chunks(4).enumerate() {
        let mut byte = 0u8;
        for (j, &c) in chunk.iter().enumerate() {
            let val = ZW.iter().position(|&z| z == c)? as u8;
            byte |= val << (6 - j * 2);
        }
        bytes[i] = byte;
    }

    Some(bytes)
}

/// Verify if a canary token in text matches the expected value for a page.
/// Returns true if the extracted canary matches what we'd generate for this path.
pub fn verify_canary(text: &str, secret: &str, page_path: &str) -> bool {
    let expected = {
        let mut hasher = Sha256::new();
        hasher.update(secret.as_bytes());
        hasher.update(b"|");
        hasher.update(page_path.as_bytes());
        let hash = hasher.finalize();
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(&hash[..8]);
        bytes
    };

    extract_canary(text).map_or(false, |found| found == expected)
}

// ---------------------------------------------------------------------------
// Crawler policy
// ---------------------------------------------------------------------------

/// Controls how the site treats automated crawlers.
///
/// Stored in the `settings` table as `crawler.policy`.
/// Default: `Standard` (allow search engines, block AI scrapers).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrawlerPolicy {
    /// No restrictions. All bots welcome.
    Open,
    /// Block known AI crawlers (robots.txt + UA block). Allow search engines.
    Standard,
    /// Block AI crawlers + rate-limit search engine crawlers.
    Restrictive,
    /// Block ALL bots. Tarpit suspected automated traffic.
    Lockdown,
}

impl CrawlerPolicy {
    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "open" => Self::Open,
            "standard" => Self::Standard,
            "restrictive" => Self::Restrictive,
            "lockdown" => Self::Lockdown,
            _ => Self::Standard,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Standard => "standard",
            Self::Restrictive => "restrictive",
            Self::Lockdown => "lockdown",
        }
    }
}

impl Default for CrawlerPolicy {
    fn default() -> Self {
        Self::Standard
    }
}

// ---------------------------------------------------------------------------
// Bot categories
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BotCategory {
    /// Search engine crawlers (Googlebot, Bingbot, etc.)
    SearchEngine,
    /// AI/LLM training crawlers (GPTBot, CCBot, etc.)
    AiScraper,
}

/// A known bot User-Agent pattern.
pub struct BotPattern {
    /// Substring to match in the User-Agent header (case-insensitive).
    pub pattern: &'static str,
    /// The name to use in `robots.txt` `User-agent:` directives.
    pub robots_name: &'static str,
    pub category: BotCategory,
}

// ---------------------------------------------------------------------------
// Known bot database
// ---------------------------------------------------------------------------

/// Comprehensive list of known bot UA patterns.
///
/// Sources:
/// - <https://darkvisitors.com/agents>
/// - <https://github.com/ai-robots-txt/ai.robots.txt>
/// - Individual bot documentation pages
pub static KNOWN_BOTS: &[BotPattern] = &[
    // ── AI / LLM scrapers ──────────────────────────────────────────────
    BotPattern { pattern: "gptbot",              robots_name: "GPTBot",              category: BotCategory::AiScraper },
    BotPattern { pattern: "chatgpt-user",        robots_name: "ChatGPT-User",        category: BotCategory::AiScraper },
    BotPattern { pattern: "oai-searchbot",       robots_name: "OAI-SearchBot",       category: BotCategory::AiScraper },
    BotPattern { pattern: "ccbot",               robots_name: "CCBot",               category: BotCategory::AiScraper },
    BotPattern { pattern: "google-extended",     robots_name: "Google-Extended",     category: BotCategory::AiScraper },
    BotPattern { pattern: "anthropic-ai",        robots_name: "anthropic-ai",        category: BotCategory::AiScraper },
    BotPattern { pattern: "claudebot",           robots_name: "ClaudeBot",           category: BotCategory::AiScraper },
    BotPattern { pattern: "claude-web",          robots_name: "Claude-Web",          category: BotCategory::AiScraper },
    BotPattern { pattern: "cohere-ai",           robots_name: "cohere-ai",           category: BotCategory::AiScraper },
    BotPattern { pattern: "bytespider",          robots_name: "Bytespider",          category: BotCategory::AiScraper },
    BotPattern { pattern: "petalbot",            robots_name: "PetalBot",            category: BotCategory::AiScraper },
    BotPattern { pattern: "perplexitybot",       robots_name: "PerplexityBot",       category: BotCategory::AiScraper },
    BotPattern { pattern: "amazonbot",           robots_name: "Amazonbot",           category: BotCategory::AiScraper },
    BotPattern { pattern: "meta-externalagent",  robots_name: "Meta-ExternalAgent",  category: BotCategory::AiScraper },
    BotPattern { pattern: "meta-externalfetcher",robots_name: "Meta-ExternalFetcher", category: BotCategory::AiScraper },
    BotPattern { pattern: "facebookbot",         robots_name: "FacebookBot",         category: BotCategory::AiScraper },
    BotPattern { pattern: "diffbot",             robots_name: "Diffbot",             category: BotCategory::AiScraper },
    BotPattern { pattern: "omgili",              robots_name: "Omgili",              category: BotCategory::AiScraper },
    BotPattern { pattern: "friendlycrawler",     robots_name: "Friendlycrawler",     category: BotCategory::AiScraper },
    BotPattern { pattern: "youbot",              robots_name: "YouBot",              category: BotCategory::AiScraper },
    BotPattern { pattern: "img2dataset",         robots_name: "img2dataset",         category: BotCategory::AiScraper },
    BotPattern { pattern: "applebot-extended",   robots_name: "Applebot-Extended",   category: BotCategory::AiScraper },
    BotPattern { pattern: "iaskspider",          robots_name: "IASKSpider",          category: BotCategory::AiScraper },
    BotPattern { pattern: "webzio-extended",     robots_name: "Webzio-Extended",     category: BotCategory::AiScraper },
    BotPattern { pattern: "isscyberriskcrawler", robots_name: "ISSCyberRiskCrawler", category: BotCategory::AiScraper },
    BotPattern { pattern: "scrapy",              robots_name: "Scrapy",              category: BotCategory::AiScraper },
    BotPattern { pattern: "timpibot",            robots_name: "Timpibot",            category: BotCategory::AiScraper },
    BotPattern { pattern: "velenpublicwebcrawler", robots_name: "VelenPublicWebCrawler", category: BotCategory::AiScraper },

    // ── Search engine crawlers ─────────────────────────────────────────
    BotPattern { pattern: "googlebot",           robots_name: "Googlebot",           category: BotCategory::SearchEngine },
    BotPattern { pattern: "bingbot",             robots_name: "Bingbot",             category: BotCategory::SearchEngine },
    BotPattern { pattern: "yandexbot",           robots_name: "YandexBot",           category: BotCategory::SearchEngine },
    BotPattern { pattern: "baiduspider",         robots_name: "Baiduspider",         category: BotCategory::SearchEngine },
    BotPattern { pattern: "duckduckbot",         robots_name: "DuckDuckBot",         category: BotCategory::SearchEngine },
    BotPattern { pattern: "slurp",               robots_name: "Slurp",               category: BotCategory::SearchEngine },
    BotPattern { pattern: "sogou",               robots_name: "Sogou",               category: BotCategory::SearchEngine },
    BotPattern { pattern: "applebot",            robots_name: "Applebot",            category: BotCategory::SearchEngine },
    BotPattern { pattern: "kagibot",             robots_name: "Kagibot",             category: BotCategory::SearchEngine },
    BotPattern { pattern: "mojeekbot",           robots_name: "MojeekBot",           category: BotCategory::SearchEngine },
    BotPattern { pattern: "qwantify",            robots_name: "Qwantify",            category: BotCategory::SearchEngine },
];

// ---------------------------------------------------------------------------
// Detection
// ---------------------------------------------------------------------------

/// Classify a User-Agent string against known bot patterns.
///
/// Returns `None` for unrecognised UAs (assumed human or unknown bot).
/// Matching is case-insensitive substring search.
pub fn classify_ua(ua: &str) -> Option<&'static BotPattern> {
    let ua_lower = ua.to_ascii_lowercase();
    // Check AI scrapers first — more specific patterns (e.g. "applebot-extended"
    // must match before the more general "applebot").
    for bot in KNOWN_BOTS {
        if bot.category == BotCategory::AiScraper && ua_lower.contains(bot.pattern) {
            return Some(bot);
        }
    }
    for bot in KNOWN_BOTS {
        if bot.category == BotCategory::SearchEngine && ua_lower.contains(bot.pattern) {
            return Some(bot);
        }
    }
    None
}

/// Should this request be blocked based on the crawler policy and UA?
pub fn should_block(policy: CrawlerPolicy, ua: &str) -> bool {
    match policy {
        CrawlerPolicy::Open => false,
        CrawlerPolicy::Standard => {
            matches!(classify_ua(ua), Some(bot) if bot.category == BotCategory::AiScraper)
        }
        CrawlerPolicy::Restrictive => {
            // Block AI scrapers; search engines are rate-limited but not blocked
            matches!(classify_ua(ua), Some(bot) if bot.category == BotCategory::AiScraper)
        }
        CrawlerPolicy::Lockdown => {
            classify_ua(ua).is_some()
        }
    }
}

// ---------------------------------------------------------------------------
// robots.txt generation
// ---------------------------------------------------------------------------

/// Generate a `robots.txt` body based on the crawler policy.
pub fn generate_robots_txt(policy: CrawlerPolicy, base_url: &str) -> String {
    let mut out = String::with_capacity(1024);

    match policy {
        CrawlerPolicy::Open => {
            out.push_str("User-agent: *\nAllow: /\nDisallow: /_kanri/\n");
        }
        CrawlerPolicy::Standard => {
            // Block AI scrapers, allow everything else
            for bot in KNOWN_BOTS {
                if bot.category == BotCategory::AiScraper {
                    out.push_str(&format!("User-agent: {}\nDisallow: /\n\n", bot.robots_name));
                }
            }
            out.push_str("User-agent: *\nAllow: /\nDisallow: /_kanri/\n");
        }
        CrawlerPolicy::Restrictive => {
            // Block AI scrapers
            for bot in KNOWN_BOTS {
                if bot.category == BotCategory::AiScraper {
                    out.push_str(&format!("User-agent: {}\nDisallow: /\n\n", bot.robots_name));
                }
            }
            // Rate-limit search engines with Crawl-delay
            out.push_str("User-agent: *\nAllow: /\nDisallow: /_kanri/\nCrawl-delay: 10\n");
        }
        CrawlerPolicy::Lockdown => {
            out.push_str("User-agent: *\nDisallow: /\n");
        }
    }

    // Sitemap (not in lockdown — no point advertising content)
    if policy != CrawlerPolicy::Lockdown {
        out.push_str(&format!("\nSitemap: {}/sitemap.xml\n", base_url));
    }

    out
}

// ---------------------------------------------------------------------------
// X-Robots-Tag header value
// ---------------------------------------------------------------------------

/// Returns the `X-Robots-Tag` header value for the given policy, or `None`
/// if no header should be added.
pub fn x_robots_tag(policy: CrawlerPolicy) -> Option<&'static str> {
    match policy {
        CrawlerPolicy::Open => None,
        CrawlerPolicy::Standard => Some("noai, noimageai"),
        CrawlerPolicy::Restrictive => Some("noai, noimageai"),
        CrawlerPolicy::Lockdown => Some("noindex, nofollow, noai, noimageai"),
    }
}

// ---------------------------------------------------------------------------
// Honeypot
// ---------------------------------------------------------------------------

/// Whether the honeypot trap is active for this policy.
/// Active on Restrictive and Lockdown — these tiers actively fight bots rather
/// than just asking nicely via robots.txt.
pub fn honeypot_active(policy: CrawlerPolicy) -> bool {
    matches!(policy, CrawlerPolicy::Restrictive | CrawlerPolicy::Lockdown)
}

// ---------------------------------------------------------------------------
// Tarpit
// ---------------------------------------------------------------------------

/// Whether to tarpit (slow-drip) a blocked bot instead of returning a clean 403.
/// Only in Lockdown mode — wastes the bot's connection pool.
pub fn should_tarpit(policy: CrawlerPolicy) -> bool {
    policy == CrawlerPolicy::Lockdown
}

// ---------------------------------------------------------------------------
// JS challenge
// ---------------------------------------------------------------------------

/// Whether the JS challenge is active for this policy.
/// Active on Restrictive and Lockdown. Blocks dumb scrapers that don't
/// execute JavaScript. Skipped for feeds, API, sitemaps, static assets.
pub fn js_challenge_active(policy: CrawlerPolicy) -> bool {
    matches!(policy, CrawlerPolicy::Restrictive | CrawlerPolicy::Lockdown)
}

/// Cookie name set by the JS challenge.
pub const JS_CHALLENGE_COOKIE: &str = "_sk";

/// Paths exempt from the JS challenge (feeds, machine-readable endpoints,
/// static assets that bots/tools legitimately fetch without JS).
pub fn js_challenge_exempt(path: &str) -> bool {
    path == "/robots.txt"
        || path == "/sitemap.xml"
        || path == "/feed.xml"
        || path.starts_with("/api/")
        || path.starts_with("/_kanri")
        || path.starts_with("/static/")
        || path.starts_with("/media/")
        || path == HONEYPOT_PATH
        // Don't challenge asset requests (CSS, JS, images, fonts)
        || path.ends_with(".css")
        || path.ends_with(".js")
        || path.ends_with(".woff2")
        || path.ends_with(".woff")
        || path.ends_with(".png")
        || path.ends_with(".jpg")
        || path.ends_with(".svg")
        || path.ends_with(".ico")
        || path.ends_with(".xml")
        || path.ends_with(".json")
}

/// Generate the tiny HTML page that sets the cookie and redirects back.
pub fn js_challenge_page(original_path: &str) -> String {
    // Minimal page: sets cookie via JS, then redirects to the original URL.
    // No-JS fallback: a meta refresh that goes to the same page (will loop,
    // which is intentional — bots without JS can't pass the challenge).
    format!(
        r#"<!DOCTYPE html>
<html><head>
<meta charset="utf-8">
<title>Verifying</title>
<script>document.cookie="{cookie}=1;path=/;SameSite=Lax;max-age=86400";location.replace("{path}");</script>
<noscript><p>This site requires JavaScript to verify you're not a bot.</p></noscript>
</head><body></body></html>"#,
        cookie = JS_CHALLENGE_COOKIE,
        path = original_path.replace('"', "&quot;"),
    )
}

/// Generate a chunk of plausible-looking HTML garbage for the tarpit.
/// Contains links to more fake pages to create an infinite crawl maze.
/// Each call produces a different page (seeded by the request path).
pub fn tarpit_chunk(path: &str) -> String {
    // Simple deterministic "hash" to vary content per path
    let seed: u32 = path.bytes().fold(0u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32));

    let words = [
        "the", "of", "and", "to", "in", "a", "is", "that", "for", "it",
        "with", "was", "on", "are", "be", "this", "have", "from", "or", "had",
        "by", "not", "but", "what", "all", "were", "when", "we", "there", "can",
        "an", "your", "which", "their", "if", "has", "will", "each", "about", "up",
        "out", "them", "then", "she", "many", "some", "so", "these", "would", "other",
    ];

    let mut out = String::with_capacity(4096);
    out.push_str("<!DOCTYPE html><html><head><title>Page</title></head><body>\n");

    // Generate 5 paragraphs of nonsense
    for p in 0..5 {
        out.push_str("<p>");
        for w in 0..40 {
            let idx = ((seed.wrapping_mul(p + 1).wrapping_add(w * 7)) as usize) % words.len();
            out.push_str(words[idx]);
            out.push(' ');
        }
        out.push_str("</p>\n");
    }

    // Generate links to more fake pages (infinite maze)
    out.push_str("<nav>\n");
    for i in 0..10 {
        let link_seed = seed.wrapping_mul(i + 1);
        let slug: String = (0..8)
            .map(|j| {
                let c = ((link_seed.wrapping_add(j * 13)) % 26) as u8 + b'a';
                c as char
            })
            .collect();
        out.push_str(&format!("<a href=\"/{slug}\">{slug}</a>\n"));
    }
    out.push_str("</nav>\n</body></html>");

    out
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_gptbot() {
        let bot = classify_ua("Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko) GPTBot/1.0").unwrap();
        assert_eq!(bot.category, BotCategory::AiScraper);
        assert_eq!(bot.robots_name, "GPTBot");
    }

    #[test]
    fn classify_googlebot() {
        let bot = classify_ua("Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)").unwrap();
        assert_eq!(bot.category, BotCategory::SearchEngine);
        assert_eq!(bot.robots_name, "Googlebot");
    }

    #[test]
    fn classify_applebot_extended_before_applebot() {
        // "Applebot-Extended" must match AI scraper, not search engine "Applebot"
        let bot = classify_ua("Applebot-Extended/1.0").unwrap();
        assert_eq!(bot.category, BotCategory::AiScraper);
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

    #[test]
    fn should_block_open_allows_all() {
        assert!(!should_block(CrawlerPolicy::Open, "GPTBot/1.0"));
        assert!(!should_block(CrawlerPolicy::Open, "Googlebot/2.1"));
    }

    #[test]
    fn should_block_standard_blocks_ai_allows_search() {
        assert!(should_block(CrawlerPolicy::Standard, "GPTBot/1.0"));
        assert!(should_block(CrawlerPolicy::Standard, "CCBot/2.0"));
        assert!(!should_block(CrawlerPolicy::Standard, "Googlebot/2.1"));
        assert!(!should_block(CrawlerPolicy::Standard, "Mozilla/5.0 (normal browser)"));
    }

    #[test]
    fn should_block_lockdown_blocks_all_bots() {
        assert!(should_block(CrawlerPolicy::Lockdown, "GPTBot/1.0"));
        assert!(should_block(CrawlerPolicy::Lockdown, "Googlebot/2.1"));
        assert!(!should_block(CrawlerPolicy::Lockdown, "Mozilla/5.0 (normal browser)"));
    }

    #[test]
    fn robots_txt_open() {
        let txt = generate_robots_txt(CrawlerPolicy::Open, "https://example.com");
        assert!(txt.contains("User-agent: *\nAllow: /"));
        assert!(txt.contains("Disallow: /_kanri/"));
        assert!(txt.contains("Sitemap: https://example.com/sitemap.xml"));
    }

    #[test]
    fn robots_txt_standard_blocks_ai() {
        let txt = generate_robots_txt(CrawlerPolicy::Standard, "https://example.com");
        assert!(txt.contains("User-agent: GPTBot\nDisallow: /"));
        assert!(txt.contains("User-agent: CCBot\nDisallow: /"));
        assert!(txt.contains("User-agent: ClaudeBot\nDisallow: /"));
        // Search engines still allowed
        assert!(txt.contains("User-agent: *\nAllow: /"));
        assert!(txt.contains("Sitemap:"));
    }

    #[test]
    fn robots_txt_restrictive_has_crawl_delay() {
        let txt = generate_robots_txt(CrawlerPolicy::Restrictive, "https://example.com");
        assert!(txt.contains("Crawl-delay: 10"));
    }

    #[test]
    fn robots_txt_lockdown_blocks_all() {
        let txt = generate_robots_txt(CrawlerPolicy::Lockdown, "https://example.com");
        assert!(txt.contains("User-agent: *\nDisallow: /"));
        assert!(!txt.contains("Sitemap:"));
    }

    #[test]
    fn x_robots_tag_values() {
        assert!(x_robots_tag(CrawlerPolicy::Open).is_none());
        assert_eq!(x_robots_tag(CrawlerPolicy::Standard).unwrap(), "noai, noimageai");
        assert!(x_robots_tag(CrawlerPolicy::Lockdown).unwrap().contains("noindex"));
    }

    #[test]
    fn policy_round_trip() {
        for p in [CrawlerPolicy::Open, CrawlerPolicy::Standard, CrawlerPolicy::Restrictive, CrawlerPolicy::Lockdown] {
            assert_eq!(CrawlerPolicy::from_str_lossy(p.as_str()), p);
        }
    }

    #[test]
    fn policy_default_is_standard() {
        assert_eq!(CrawlerPolicy::default(), CrawlerPolicy::Standard);
    }

    #[test]
    fn unknown_policy_string_defaults_to_standard() {
        assert_eq!(CrawlerPolicy::from_str_lossy("garbage"), CrawlerPolicy::Standard);
    }

    // ── Honeypot ──

    #[test]
    fn honeypot_active_only_for_restrictive_and_lockdown() {
        assert!(!honeypot_active(CrawlerPolicy::Open));
        assert!(!honeypot_active(CrawlerPolicy::Standard));
        assert!(honeypot_active(CrawlerPolicy::Restrictive));
        assert!(honeypot_active(CrawlerPolicy::Lockdown));
    }

    // ── Tarpit ──

    #[test]
    fn tarpit_only_in_lockdown() {
        assert!(!should_tarpit(CrawlerPolicy::Open));
        assert!(!should_tarpit(CrawlerPolicy::Standard));
        assert!(!should_tarpit(CrawlerPolicy::Restrictive));
        assert!(should_tarpit(CrawlerPolicy::Lockdown));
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
    fn js_challenge_active_only_restrictive_lockdown() {
        assert!(!js_challenge_active(CrawlerPolicy::Open));
        assert!(!js_challenge_active(CrawlerPolicy::Standard));
        assert!(js_challenge_active(CrawlerPolicy::Restrictive));
        assert!(js_challenge_active(CrawlerPolicy::Lockdown));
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

    #[test]
    fn js_challenge_page_contains_cookie_and_redirect() {
        let html = js_challenge_page("/blog/test");
        assert!(html.contains("_sk=1"));
        assert!(html.contains("/blog/test"));
        assert!(html.contains("<script>"));
    }

    #[test]
    fn js_challenge_page_escapes_quotes_in_path() {
        let html = js_challenge_page(r#"/page"evil"#);
        assert!(!html.contains(r#""/page"evil""#));
        assert!(html.contains("&quot;"));
    }

    // ── Canary tokens ──

    #[test]
    fn canary_active_standard_and_above() {
        assert!(!canary_active(CrawlerPolicy::Open));
        assert!(canary_active(CrawlerPolicy::Standard));
        assert!(canary_active(CrawlerPolicy::Restrictive));
        assert!(canary_active(CrawlerPolicy::Lockdown));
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
        let extracted = extract_canary(&token).unwrap();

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

    #[test]
    fn canary_invisible_in_display() {
        let token = canary_token("key", "/page");
        // All chars between markers should be zero-width (invisible)
        let inner: String = token.chars()
            .filter(|&c| c != CANARY_MARKER)
            .collect();
        for c in inner.chars() {
            assert!(ZW.contains(&c), "non-ZW char found: U+{:04X}", c as u32);
        }
    }
}
