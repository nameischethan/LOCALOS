//! Minimal Ollama client. Optional: LOCAL OS works without it.
//!
//! Privacy guard: the URL must point at this machine (localhost / loopback).
//! Document text is therefore never sent to another host.

use std::net::IpAddr;
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};

use crate::error::{CoreError, Result};

#[derive(Clone, Debug)]
pub struct OllamaConfig {
    pub url: String,
    /// Empty = use the first installed model.
    pub model: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AiStatus {
    /// "ready" | "no_model" | "unavailable"
    pub state: String,
    pub url: String,
    pub models: Vec<String>,
    pub selected: Option<String>,
    pub message: String,
}

pub fn validate_url(raw: &str) -> Result<reqwest::Url> {
    let url = reqwest::Url::parse(raw.trim())
        .map_err(|_| CoreError::Invalid("the Ollama address is not a valid URL".into()))?;
    if url.scheme() != "http" {
        return Err(CoreError::Invalid(
            "the Ollama address must start with http://".into(),
        ));
    }
    let host = url
        .host_str()
        .unwrap_or("")
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    let loopback = host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false);
    if !loopback {
        return Err(CoreError::Invalid(
            "for privacy, the local AI server must run on this computer (localhost / 127.0.0.1)"
                .into(),
        ));
    }
    Ok(url)
}

fn endpoint(base: &reqwest::Url, path: &str) -> String {
    format!(
        "{}/{}",
        base.as_str().trim_end_matches('/'),
        path.trim_start_matches('/')
    )
}

pub async fn status(client: &reqwest::Client, cfg: &OllamaConfig) -> AiStatus {
    let unavailable = |message: String| AiStatus {
        state: "unavailable".into(),
        url: cfg.url.clone(),
        models: vec![],
        selected: None,
        message,
    };
    let base = match validate_url(&cfg.url) {
        Ok(u) => u,
        Err(e) => return unavailable(e.to_string()),
    };
    let response = client
        .get(endpoint(&base, "api/tags"))
        .timeout(Duration::from_secs(2))
        .send()
        .await;
    let body: Value = match response {
        Ok(r) if r.status().is_success() => match r.json().await {
            Ok(v) => v,
            Err(_) => return unavailable("Ollama replied with something unexpected".into()),
        },
        Ok(r) => return unavailable(format!("Ollama answered with HTTP {}", r.status())),
        Err(_) => {
            return unavailable(
                "Ollama isn't running. Document search still works; install Ollama and pull a model for written answers.".into(),
            )
        }
    };
    let models: Vec<String> = body["models"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|m| m["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    if models.is_empty() {
        return AiStatus {
            state: "no_model".into(),
            url: cfg.url.clone(),
            models,
            selected: None,
            message: "Ollama is running but has no models. Run `ollama pull llama3.2` to add one."
                .into(),
        };
    }
    let selected = if !cfg.model.is_empty() && models.contains(&cfg.model) {
        cfg.model.clone()
    } else {
        models[0].clone()
    };
    AiStatus {
        state: "ready".into(),
        url: cfg.url.clone(),
        message: format!("Using {selected} on this computer"),
        selected: Some(selected),
        models,
    }
}

pub async fn chat(
    client: &reqwest::Client,
    cfg: &OllamaConfig,
    model: &str,
    system: &str,
    user: &str,
) -> Result<String> {
    let base = validate_url(&cfg.url)?;
    let body = json!({
        "model": model,
        "stream": false,
        "options": { "temperature": 0.2 },
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": user }
        ]
    });
    let response = client
        .post(endpoint(&base, "api/chat"))
        .timeout(Duration::from_secs(300))
        .json(&body)
        .send()
        .await
        .map_err(|e| CoreError::Other(format!("could not reach Ollama: {e}")))?;
    if !response.status().is_success() {
        return Err(CoreError::Other(format!(
            "Ollama returned HTTP {}",
            response.status()
        )));
    }
    let value: Value = response
        .json()
        .await
        .map_err(|e| CoreError::Other(format!("bad Ollama reply: {e}")))?;
    value["message"]["content"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| CoreError::Other("Ollama reply had no message".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_loopback_http_urls_are_accepted() {
        assert!(validate_url("http://127.0.0.1:11434").is_ok());
        assert!(validate_url("http://localhost:11434").is_ok());
        assert!(validate_url("http://[::1]:11434").is_ok());
        assert!(validate_url("http://192.168.1.20:11434").is_err());
        assert!(validate_url("http://example.com").is_err());
        assert!(validate_url("https://127.0.0.1").is_err());
        assert!(validate_url("not a url").is_err());
    }
}
