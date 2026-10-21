use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq)]
pub struct CategoryConfig {
    pub name: String,
    pub description: Option<String>,
    /// Emoji or short text displayed as category icon.
    pub icon: Option<String>,
    /// Hex color (e.g. "#e74c3c") used as accent on category cards.
    pub color: Option<String>,
}

/// Default palette for auto-assigning colors when none is set.
pub const CATEGORY_PALETTE: &[&str] = &[
    "#6366f1", // indigo
    "#f59e0b", // amber
    "#10b981", // emerald
    "#ef4444", // red
    "#8b5cf6", // violet
    "#06b6d4", // cyan
    "#f97316", // orange
    "#ec4899", // pink
];
