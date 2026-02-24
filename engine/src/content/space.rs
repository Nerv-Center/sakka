use std::collections::HashMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct SpaceConfig {
    pub name: String,
    pub description: Option<String>,
    pub theme: Option<String>,
    pub style: Option<HashMap<String, String>>,
}
