use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct SpaceConfig {
    pub name: String,
    pub description: Option<String>,
    pub theme: Option<String>,
    #[serde(default = "default_space_type")]
    pub space_type: String,
}

fn default_space_type() -> String {
    "blog".to_string()
}
