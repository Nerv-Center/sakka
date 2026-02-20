use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct SubblogConfig {
    pub name: String,
    pub description: Option<String>,
    pub theme: Option<String>,
}
