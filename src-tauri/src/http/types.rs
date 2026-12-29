use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestConfig {
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub headers: Vec<KeyValuePair>,
    #[serde(default)]
    pub params: Vec<KeyValuePair>,
    #[serde(default)]
    pub body: RequestBody,
    #[serde(default)]
    pub auth: AuthConfig,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyValuePair {
    pub key: String,
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RequestBody {
    #[serde(rename = "type", default = "default_body_type")]
    pub body_type: String,
    #[serde(default)]
    pub content: String,
}

fn default_body_type() -> String {
    "json".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AuthConfig {
    #[serde(rename = "type", default = "default_auth_type")]
    pub auth_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_value: Option<String>,
}

pub(crate) enum AuthValue<'a> {
    Bearer(&'a str),
    Basic(&'a str, &'a str),
    Raw(&'a str),
}

impl AuthConfig {
    /// Use the same completeness checks for execution and the masked MCP preview.
    pub(crate) fn header(&self) -> Option<(&str, AuthValue<'_>)> {
        match self.auth_type.as_str() {
            "bearer" => Some(("Authorization", AuthValue::Bearer(self.token.as_deref()?))),
            "basic" => Some((
                "Authorization",
                AuthValue::Basic(self.username.as_deref()?, self.password.as_deref()?),
            )),
            "api_key" => Some((
                self.header_name.as_deref()?,
                AuthValue::Raw(self.header_value.as_deref()?),
            )),
            _ => None,
        }
    }
}

fn default_auth_type() -> String {
    "none".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HttpResponse {
    pub status: u16,
    pub status_text: String,
    pub headers: HashMap<String, String>,
    pub body: String,
    pub size: u64,
    pub timing: ResponseTiming,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResponseTiming {
    pub total_ms: u64,
}

/// Event payload for streaming request execution progress
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "phase")]
pub enum ExecutionProgress {
    #[serde(rename = "resolving")]
    Resolving { execution_id: String },
    #[serde(rename = "connecting")]
    Connecting { execution_id: String, url: String },
    #[serde(rename = "sending")]
    Sending { execution_id: String },
    #[serde(rename = "complete")]
    Complete {
        execution_id: String,
        response: HttpResponse,
    },
    #[serde(rename = "error")]
    Error { execution_id: String, error: String },
}
