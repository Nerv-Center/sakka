//! Filename-based font metadata shared by the CLI builder and font API.
//! This does not inspect font bytes or validate uploaded files.

use serde::Serialize;

/// Font format for CSS `format()` hint.
fn css_format(ext: &str) -> &'static str {
    match ext {
        "woff2" => "woff2",
        _ => "woff2",
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FontMeta {
    pub family: String,
    pub weight: String,
    pub style: String,
    pub format: String,
}

// ── Metadata extraction ──────────────────────────────────────────────────

/// Known weight/style suffixes stripped from filenames to derive the family name.
const WEIGHT_SUFFIXES: &[(&str, &str)] = &[
    ("ExtraLight", "200"),
    ("UltraLight", "200"),
    ("ExtraBold", "800"),
    ("UltraBold", "800"),
    ("SemiBold", "600"),
    ("DemiBold", "600"),
    ("BoldItalic", "700"),
    ("Bold", "700"),
    ("Light", "300"),
    ("Medium", "500"),
    ("Regular", "400"),
    ("Thin", "100"),
    ("Black", "900"),
    ("Heavy", "900"),
    ("Variable", "100 900"),
    ("VF", "100 900"),
];

/// Extract font metadata from a filename.
///
/// Examples:
/// - `"inter-variable.woff2"` → family "Inter", weight "100 900"
/// - `"Lora-BoldItalic.ttf"` → family "Lora", weight "700", style "italic"
/// - `"SourceSansPro-Regular.otf"` → family "Source Sans Pro", weight "400"
pub fn font_meta_from_filename(filename: &str) -> FontMeta {
    let ext = filename.rsplit('.').next().unwrap_or("").to_lowercase();
    let stem = filename
        .strip_suffix(&format!(".{}", ext))
        .unwrap_or(filename);

    let (family_raw, suffix) = match stem.rsplit_once('-') {
        Some((fam, suf)) => (fam, suf),
        None => (stem, ""),
    };

    let suffix_lower = suffix.to_lowercase();
    let mut weight = "400".to_string();
    let mut style = "normal".to_string();
    let mut suffix_recognized = false;

    for &(pattern, w) in WEIGHT_SUFFIXES {
        if suffix_lower == pattern.to_lowercase() {
            weight = w.to_string();
            suffix_recognized = true;
            break;
        }
    }

    if suffix_lower.contains("italic") || suffix_lower == "it" {
        style = "italic".to_string();
    }

    let family_stem = if suffix_recognized || suffix.is_empty() {
        family_raw.to_string()
    } else {
        format!("{}-{}", family_raw, suffix)
    };

    let family = humanize_family(&family_stem);

    FontMeta {
        family,
        weight,
        style,
        format: css_format(&ext).to_string(),
    }
}

/// Convert a raw family stem into a human-readable font family name.
///
/// - Splits on hyphens/underscores
/// - Splits CamelCase ("SourceSansPro" → "Source Sans Pro")
/// - Preserves consecutive uppercase runs ("IBMPlexMono" → "IBM Plex Mono")
/// - Title-cases each word
fn humanize_family(stem: &str) -> String {
    let parts: Vec<&str> = stem.split(['-', '_']).collect();
    let mut words = Vec::new();

    for part in parts {
        let chars: Vec<char> = part.chars().collect();
        let mut start = 0;
        for i in 1..chars.len() {
            let split = chars[i].is_uppercase()
                && (i + 1 < chars.len()
                    && chars[i + 1].is_lowercase()
                    && chars[i - 1].is_uppercase()
                    || !chars[i - 1].is_uppercase());
            if split {
                let word: String = chars[start..i].iter().collect();
                if !word.is_empty() {
                    words.push(word);
                }
                start = i;
            }
        }
        let last: String = chars[start..].iter().collect();
        if !last.is_empty() {
            words.push(last);
        }
    }

    if words.is_empty() {
        stem.to_string()
    } else {
        words
            .iter()
            .map(|w| {
                let all_upper = w.len() > 1 && w.chars().all(|c| c.is_uppercase());
                if all_upper { w.clone() } else { title_case(w) }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn title_case(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(c) => {
            let upper: String = c.to_uppercase().collect();
            upper + &chars.as_str().to_lowercase()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_inter_variable() {
        let m = font_meta_from_filename("inter-variable.woff2");
        assert_eq!(m.family, "Inter");
        assert_eq!(m.weight, "100 900");
        assert_eq!(m.style, "normal");
        assert_eq!(m.format, "woff2");
    }

    #[test]
    fn test_lora_bold_italic() {
        let m = font_meta_from_filename("Lora-BoldItalic.woff2");
        assert_eq!(m.family, "Lora");
        assert_eq!(m.weight, "700");
        assert_eq!(m.style, "italic");
        assert_eq!(m.format, "woff2");
    }

    #[test]
    fn test_source_sans_pro_regular() {
        let m = font_meta_from_filename("SourceSansPro-Regular.woff2");
        assert_eq!(m.family, "Source Sans Pro");
        assert_eq!(m.weight, "400");
        assert_eq!(m.style, "normal");
        assert_eq!(m.format, "woff2");
    }

    #[test]
    fn test_roboto_thin() {
        let m = font_meta_from_filename("Roboto-Thin.woff2");
        assert_eq!(m.family, "Roboto");
        assert_eq!(m.weight, "100");
        assert_eq!(m.style, "normal");
    }

    #[test]
    fn test_simple_name_no_suffix() {
        let m = font_meta_from_filename("Merriweather.woff2");
        assert_eq!(m.family, "Merriweather");
        assert_eq!(m.weight, "400");
        assert_eq!(m.style, "normal");
    }

    #[test]
    fn test_hyphenated_family() {
        let m = font_meta_from_filename("fira-code-VF.woff2");
        assert_eq!(m.family, "Fira Code");
        assert_eq!(m.weight, "100 900");
    }

    #[test]
    fn test_semibold() {
        let m = font_meta_from_filename("OpenSans-SemiBold.woff2");
        assert_eq!(m.family, "Open Sans");
        assert_eq!(m.weight, "600");
        assert_eq!(m.format, "woff2");
    }

    #[test]
    fn test_extrabold() {
        let m = font_meta_from_filename("Nunito-ExtraBold.ttf");
        assert_eq!(m.family, "Nunito");
        assert_eq!(m.weight, "800");
    }

    #[test]
    fn test_black_weight() {
        let m = font_meta_from_filename("Montserrat-Black.woff2");
        assert_eq!(m.family, "Montserrat");
        assert_eq!(m.weight, "900");
    }

    #[test]
    fn test_unknown_suffix_kept_in_family() {
        let m = font_meta_from_filename("CustomFont-Display.woff2");
        assert_eq!(m.family, "Custom Font Display");
        assert_eq!(m.weight, "400");
    }

    #[test]
    fn test_css_format() {
        assert_eq!(css_format("woff2"), "woff2");
    }

    #[test]
    fn test_humanize_camel_case() {
        assert_eq!(humanize_family("SourceSansPro"), "Source Sans Pro");
        assert_eq!(humanize_family("inter"), "Inter");
        assert_eq!(humanize_family("IBMPlexMono"), "IBM Plex Mono");
    }
}
