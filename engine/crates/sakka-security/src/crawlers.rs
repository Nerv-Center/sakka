//! Known bot/crawler User-Agent patterns and crawler policy logic.
//!
//! Used by:
//! - Dynamic `robots.txt` generation
//! - `X-Robots-Tag` header injection
//! - Bot UA detection middleware (block / tarpit)
//! - Honeypot trap (invisible link → auto-ban)
//! - Tarpit (slow-drip garbage for Lockdown mode)

use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

/// The honeypot trap path. Injected as an invisible link in public pages.
/// A signal of automated link traversal, not proof of malicious intent.
pub const HONEYPOT_PATH: &str = "/_sakka/crawler-trap";

mod clearance;
pub use clearance::{
    JS_CHALLENGE_COOKIE, clearance_token, js_challenge_page, valid_clearance_cookie,
};
pub mod identity;

/// Inject independently of the selected theme so existing/custom themes also
/// gain the dedicated trap when rebuilt. Never claim a well-known protocol URL.
pub fn inject_honeypot(html: &str) -> String {
    if html.contains("id=\"sakka-crawler-trap\"") {
        return html.to_string();
    }
    let Some(pos) = html.rfind("</body>") else {
        return html.to_string();
    };
    let tag = format!(
        r#"<a id="sakka-crawler-trap" href="{HONEYPOT_PATH}" aria-hidden="true" tabindex="-1" style="display:none">traffic policy</a>"#
    );
    let mut output = String::with_capacity(html.len() + tag.len());
    output.push_str(&html[..pos]);
    output.push_str(&tag);
    output.push_str(&html[pos..]);
    output
}

// ---------------------------------------------------------------------------
// Canary tokens
// ---------------------------------------------------------------------------

/// Whether canary tokens should be embedded in rendered pages.
/// Active whenever any AI-blocking flag is on — passive, invisible, zero cost.
pub fn canary_active(flags: &CrawlerFlags) -> bool {
    flags.ai_robots || flags.ai_403 || flags.ai_x_robots || flags.honeypot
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
/// Uses HMAC-SHA256(secret, path). The first 8 bytes of the MAC are
/// encoded as 32 zero-width characters wrapped in marker chars.
///
/// The `secret` should be a site-specific key stored in the DB settings.
pub fn canary_token(secret: &str, page_path: &str) -> String {
    let mut mac =
        HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key length");
    mac.update(page_path.as_bytes());
    let hash = mac.finalize().into_bytes();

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
    let tag = format!(
        r#"<span aria-hidden="true" style="font-size:0">{}</span>"#,
        token
    );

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
        let mut mac =
            HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key length");
        mac.update(page_path.as_bytes());
        let hash = mac.finalize().into_bytes();
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(&hash[..8]);
        bytes
    };

    extract_canary(text) == Some(expected)
}

// ---------------------------------------------------------------------------
// Crawler policy
// ---------------------------------------------------------------------------

/// Controls how the site treats automated crawlers.
///
/// Stored in the `settings` table as `crawler.policy`.
/// Default: `Standard` (allow search indexing and publish advisory AI opt-outs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CrawlerPolicy {
    /// No restrictions. All bots welcome.
    Open,
    /// Publish advisory AI opt-outs in robots.txt and response headers. Allow search engines.
    Standard,
    /// Add known-AI User-Agent blocking, honeypot detection, and a JavaScript check.
    Restrictive,
    /// Request no indexing, block known crawler User-Agents, and delay blocked traffic.
    Lockdown,
    /// User-defined combination of individual flags.
    Custom,
}

impl CrawlerPolicy {
    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "open" => Self::Open,
            "standard" => Self::Standard,
            "restrictive" => Self::Restrictive,
            "lockdown" => Self::Lockdown,
            "custom" => Self::Custom,
            _ => Self::Standard,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Standard => "standard",
            Self::Restrictive => "restrictive",
            Self::Lockdown => "lockdown",
            Self::Custom => "custom",
        }
    }
}

impl Default for CrawlerPolicy {
    fn default() -> Self {
        Self::Standard
    }
}

// ---------------------------------------------------------------------------
// Resolved crawler flags
// ---------------------------------------------------------------------------

/// Resolved set of boolean flags that control crawler behavior.
///
/// For preset policies, these are derived deterministically from the enum.
/// For `Custom`, they are read from individual `crawler.*` DB settings.
#[derive(Debug, Clone, Copy, Serialize, schemars::JsonSchema)]
pub struct CrawlerFlags {
    /// Allow search indexing; `false` publishes no-index rules and blocks known search UAs.
    pub seo_index: bool,
    /// Publish advisory robots.txt `Disallow` directives for known AI crawlers.
    pub ai_robots: bool,
    /// Return 403 Forbidden to known AI scraper User-Agents.
    pub ai_403: bool,
    /// Send `X-Robots-Tag: noai, noimageai` header on public pages.
    pub ai_x_robots: bool,
    /// Enable invisible honeypot link — auto-ban IPs that follow it.
    pub honeypot: bool,
    /// Delay responses already blocked by crawler policy and return junk HTML.
    pub tarpit: bool,
}

impl CrawlerFlags {
    /// Resolve flags from a preset policy (not `Custom`).
    pub fn from_policy(policy: CrawlerPolicy) -> Self {
        match policy {
            CrawlerPolicy::Open => Self {
                seo_index: true,
                ai_robots: false,
                ai_403: false,
                ai_x_robots: false,
                honeypot: false,
                tarpit: false,
            },
            CrawlerPolicy::Standard => Self {
                seo_index: true,
                ai_robots: true,
                ai_403: false,
                ai_x_robots: true,
                honeypot: false,
                tarpit: false,
            },
            CrawlerPolicy::Restrictive => Self {
                seo_index: true,
                ai_robots: true,
                ai_403: true,
                ai_x_robots: true,
                honeypot: true,
                tarpit: false,
            },
            CrawlerPolicy::Lockdown => Self {
                seo_index: false,
                ai_robots: true,
                ai_403: true,
                ai_x_robots: true,
                honeypot: true,
                tarpit: true,
            },
            CrawlerPolicy::Custom => {
                // Fallback — caller should use from_db_settings() for Custom.
                Self::from_policy(CrawlerPolicy::Standard)
            }
        }
    }

    /// Build flags from DB runtime_settings map (for Custom policy).
    pub fn from_db_settings(settings: &std::collections::HashMap<String, String>) -> Self {
        let b = |key: &str, default: bool| -> bool {
            settings.get(key).map_or(default, |v| v == "true")
        };
        Self {
            seo_index: b("crawler.seo_index", true),
            ai_robots: b("crawler.ai_robots", true),
            ai_403: b("crawler.ai_403", false),
            ai_x_robots: b("crawler.ai_xrobots", true),
            honeypot: b("crawler.honeypot", false),
            tarpit: b("crawler.tarpit", false),
        }
    }
}

// ---------------------------------------------------------------------------
// Bot categories
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BotCategory {
    /// Search engine crawlers (Googlebot, Bingbot, etc.)
    SearchEngine,
    /// AI training crawlers, AI search crawlers and user-triggered AI fetchers.
    AiScraper,
}

/// A known bot User-Agent pattern.
pub struct BotPattern {
    /// HTTP User-Agent substring (case-insensitive), or None for robots-only tokens.
    pub pattern: Option<&'static str>,
    /// The name to use in `robots.txt` `User-agent:` directives.
    pub robots_name: &'static str,
    pub category: BotCategory,
}

// ---------------------------------------------------------------------------
// Known bot database
// ---------------------------------------------------------------------------

/// Known bot identifiers. Robots-only usage controls have no HTTP pattern.
/// Current OpenAI, Anthropic, Google, Apple and Perplexity identifiers reviewed
/// 2026-09-19 against their operator documentation. This is not exhaustive.
/// - https://developers.openai.com/api/docs/bots
/// - https://support.claude.com/en/articles/8896518
/// - https://docs.perplexity.ai/docs/resources/perplexity-crawlers
/// - https://developers.google.com/crawling/docs/crawlers-fetchers/google-common-crawlers
/// - https://support.apple.com/en-us/119829
///
/// Sources:
/// - <https://darkvisitors.com/agents>
/// - <https://github.com/ai-robots-txt/ai.robots.txt>
/// - Individual bot documentation pages
pub static KNOWN_BOTS: &[BotPattern] = &[
    // ── AI / LLM scrapers ──────────────────────────────────────────────
    BotPattern {
        pattern: Some("gptbot"),
        robots_name: "GPTBot",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("chatgpt-user"),
        robots_name: "ChatGPT-User",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("oai-searchbot"),
        robots_name: "OAI-SearchBot",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("ccbot"),
        robots_name: "CCBot",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: None,
        robots_name: "Google-Extended",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("anthropic-ai"),
        robots_name: "anthropic-ai",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("claudebot"),
        robots_name: "ClaudeBot",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("claude-web"),
        robots_name: "Claude-Web",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("cohere-ai"),
        robots_name: "cohere-ai",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("bytespider"),
        robots_name: "Bytespider",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("petalbot"),
        robots_name: "PetalBot",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("perplexitybot"),
        robots_name: "PerplexityBot",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("amazonbot"),
        robots_name: "Amazonbot",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("meta-externalagent"),
        robots_name: "Meta-ExternalAgent",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("meta-externalfetcher"),
        robots_name: "Meta-ExternalFetcher",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("facebookbot"),
        robots_name: "FacebookBot",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("diffbot"),
        robots_name: "Diffbot",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("omgili"),
        robots_name: "Omgili",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("friendlycrawler"),
        robots_name: "Friendlycrawler",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("youbot"),
        robots_name: "YouBot",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("img2dataset"),
        robots_name: "img2dataset",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: None,
        robots_name: "Applebot-Extended",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("iaskspider"),
        robots_name: "IASKSpider",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("webzio-extended"),
        robots_name: "Webzio-Extended",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("isscyberriskcrawler"),
        robots_name: "ISSCyberRiskCrawler",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("scrapy"),
        robots_name: "Scrapy",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("timpibot"),
        robots_name: "Timpibot",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("velenpublicwebcrawler"),
        robots_name: "VelenPublicWebCrawler",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("claude-searchbot"),
        robots_name: "Claude-SearchBot",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("claude-user"),
        robots_name: "Claude-User",
        category: BotCategory::AiScraper,
    },
    BotPattern {
        pattern: Some("perplexity-user"),
        robots_name: "Perplexity-User",
        category: BotCategory::AiScraper,
    },
    // ── Search engine crawlers ─────────────────────────────────────────
    BotPattern {
        pattern: Some("googlebot"),
        robots_name: "Googlebot",
        category: BotCategory::SearchEngine,
    },
    BotPattern {
        pattern: Some("bingbot"),
        robots_name: "Bingbot",
        category: BotCategory::SearchEngine,
    },
    BotPattern {
        pattern: Some("yandexbot"),
        robots_name: "YandexBot",
        category: BotCategory::SearchEngine,
    },
    BotPattern {
        pattern: Some("baiduspider"),
        robots_name: "Baiduspider",
        category: BotCategory::SearchEngine,
    },
    BotPattern {
        pattern: Some("duckduckbot"),
        robots_name: "DuckDuckBot",
        category: BotCategory::SearchEngine,
    },
    BotPattern {
        pattern: Some("slurp"),
        robots_name: "Slurp",
        category: BotCategory::SearchEngine,
    },
    BotPattern {
        pattern: Some("sogou"),
        robots_name: "Sogou",
        category: BotCategory::SearchEngine,
    },
    BotPattern {
        pattern: Some("applebot"),
        robots_name: "Applebot",
        category: BotCategory::SearchEngine,
    },
    BotPattern {
        pattern: Some("kagibot"),
        robots_name: "Kagibot",
        category: BotCategory::SearchEngine,
    },
    BotPattern {
        pattern: Some("mojeekbot"),
        robots_name: "MojeekBot",
        category: BotCategory::SearchEngine,
    },
    BotPattern {
        pattern: Some("qwantify"),
        robots_name: "Qwantify",
        category: BotCategory::SearchEngine,
    },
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
    // Give explicit AI identifiers priority over search identifiers.
    // Robots-only product tokens never identify a network client.
    for bot in KNOWN_BOTS {
        if bot.category == BotCategory::AiScraper
            && bot
                .pattern
                .is_some_and(|pattern| ua_lower.contains(pattern))
        {
            return Some(bot);
        }
    }
    KNOWN_BOTS
        .iter()
        .find(|&bot| {
            bot.category == BotCategory::SearchEngine
                && bot
                    .pattern
                    .is_some_and(|pattern| ua_lower.contains(pattern))
        })
        .map(|v| v as _)
}

/// Should this request be blocked (403) based on crawler flags and UA?
pub fn should_block(flags: &CrawlerFlags, ua: &str) -> bool {
    let bot = match classify_ua(ua) {
        Some(b) => b,
        None => return false,
    };
    match bot.category {
        BotCategory::AiScraper => flags.ai_403,
        BotCategory::SearchEngine => !flags.seo_index,
    }
}

// ---------------------------------------------------------------------------
// robots.txt generation
// ---------------------------------------------------------------------------

/// Generate a `robots.txt` body based on crawler flags.
pub fn generate_robots_txt(flags: &CrawlerFlags, base_url: &str) -> String {
    let mut out = String::with_capacity(1024);

    if !flags.seo_index && !flags.ai_robots {
        // Block everything
        out.push_str("User-agent: *\nDisallow: /\n");
    } else {
        // Block AI scrapers via robots.txt if requested
        if flags.ai_robots {
            for bot in KNOWN_BOTS {
                if bot.category == BotCategory::AiScraper {
                    out.push_str(&format!("User-agent: {}\nDisallow: /\n\n", bot.robots_name));
                }
            }
        }

        // Wildcard rule for everything else
        if flags.seo_index {
            // Honeypot-active policies get crawl-delay for rate-limiting
            if flags.honeypot {
                out.push_str("User-agent: *\nAllow: /\nDisallow: /_kanri/\nCrawl-delay: 10\n");
            } else {
                out.push_str("User-agent: *\nAllow: /\nDisallow: /_kanri/\n");
            }
            // The hidden link exists in generated pages regardless of policy.
            // Compliant crawlers must never follow it, including after a policy change.
            out.push_str(&format!("Disallow: {HONEYPOT_PATH}\n"));
        } else {
            out.push_str("User-agent: *\nDisallow: /\n");
        }
    }

    // Sitemap (only if search engines can see the site and base_url is absolute)
    if flags.seo_index && base_url.starts_with("http") {
        out.push_str(&format!("\nSitemap: {}/sitemap.xml\n", base_url));
    }

    out
}

// ---------------------------------------------------------------------------
// X-Robots-Tag header value
// ---------------------------------------------------------------------------

/// Returns the `X-Robots-Tag` header value based on flags, or `None`
/// if no header should be added.
pub fn x_robots_tag(flags: &CrawlerFlags) -> Option<&'static str> {
    match (flags.seo_index, flags.ai_x_robots) {
        (false, true) => Some("noindex, nofollow, noai, noimageai"),
        (false, false) => Some("noindex, nofollow"),
        (true, true) => Some("noai, noimageai"),
        (true, false) => None,
    }
}

// ---------------------------------------------------------------------------
// Honeypot
// ---------------------------------------------------------------------------

/// Whether the honeypot trap is active.
pub fn honeypot_active(flags: &CrawlerFlags) -> bool {
    flags.honeypot
}

// ---------------------------------------------------------------------------
// Tarpit
// ---------------------------------------------------------------------------

/// Whether to tarpit (slow-drip) a blocked bot instead of returning a clean 403.
pub fn should_tarpit(flags: &CrawlerFlags) -> bool {
    flags.tarpit
}

// ---------------------------------------------------------------------------
// JS challenge
// ---------------------------------------------------------------------------

/// Whether the JS challenge is active.
/// Enabled when honeypot or tarpit is on — these are the aggressive tiers
/// that benefit from filtering out dumb scrapers.
pub fn js_challenge_active(flags: &CrawlerFlags) -> bool {
    flags.honeypot || flags.tarpit
}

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

/// Generate a chunk of plausible-looking HTML garbage for the tarpit.
/// Contains links to more fake pages to create an infinite crawl maze.
/// Each call produces a different page (seeded by the request path).
pub fn tarpit_chunk(path: &str) -> String {
    // Simple deterministic "hash" to vary content per path
    let seed: u32 = path
        .bytes()
        .fold(0u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32));

    let words = [
        "the", "of", "and", "to", "in", "a", "is", "that", "for", "it", "with", "was", "on", "are",
        "be", "this", "have", "from", "or", "had", "by", "not", "but", "what", "all", "were",
        "when", "we", "there", "can", "an", "your", "which", "their", "if", "has", "will", "each",
        "about", "up", "out", "them", "then", "she", "many", "some", "so", "these", "would",
        "other",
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
mod tests;

#[cfg(test)]
mod hardening_tests {
    use super::*;

    #[test]
    fn current_ai_fetchers_are_covered() {
        let flags = CrawlerFlags::from_policy(CrawlerPolicy::Restrictive);
        let robots = generate_robots_txt(&flags, "https://example.com");
        for agent in ["Claude-SearchBot", "Claude-User", "Perplexity-User"] {
            assert!(
                should_block(&flags, &format!("Mozilla/5.0 {agent}/1.0")),
                "{agent}"
            );
            assert!(
                robots.contains(&format!("User-agent: {agent}\nDisallow: /")),
                "{agent}"
            );
        }
    }

    #[test]
    fn honeypot_does_not_claim_a_well_known_protocol_path() {
        assert!(!HONEYPOT_PATH.starts_with("/.well-known/"));
        let template = include_str!("../../../scaffold/themes/vanilla-base/base.html");
        let rendered = inject_honeypot("<html><body>Content</body></html>");
        assert!(rendered.contains(HONEYPOT_PATH));
        assert_eq!(inject_honeypot(&rendered), rendered);
        assert_eq!(inject_honeypot("no body"), "no body");
        assert!(!template.contains("/.well-known/traffic-advice"));
    }
}

pub mod observation;
