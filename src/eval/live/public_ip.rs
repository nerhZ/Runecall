//! Keyless public IP lookup via ipify.

use crate::eval::concise::{command_text, normalize_phrase};
use crate::eval::live::http;
use crate::eval::{EvalModule, EvaluationResult, ResultAction};

pub fn parse_query(input: &str) -> bool {
    let normalized = normalize_phrase(command_text(input)).to_ascii_lowercase();
    matches!(
        normalized.as_str(),
        "public ip"
            | "my ip"
            | "what is my ip"
            | "what's my ip"
            | "whats my ip"
            | "my public ip"
            | "public ip address"
    )
}

pub fn fetch_public_ip(raw_query: &str) -> Result<EvaluationResult, String> {
    let raw = http::get_text("https://api.ipify.org?format=json")?;
    parse_response(raw_query, &raw)
}

pub fn parse_response(raw_query: &str, raw: &str) -> Result<EvaluationResult, String> {
    let value: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid public IP response: {e}"))?;
    let raw_ip = value
        .get("ip")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Public IP service returned no address".to_owned())?;
    let ip: std::net::IpAddr = raw_ip
        .parse()
        .map_err(|_| "Public IP service returned an invalid address".to_owned())?;
    let ip = ip.to_string();
    Ok(EvaluationResult::new(
        EvalModule::PublicIp,
        raw_query,
        "Public IP address".to_owned(),
        ip.clone(),
        ip,
        None,
        vec![ResultAction::RefreshPublicIp],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_public_ip_queries_and_parses_response() {
        assert!(parse_query("public ip"));
        assert!(parse_query("  public   ip  "));
        assert!(parse_query("My IP"));
        assert!(parse_query("what is my ip"));
        assert!(parse_query("what's my ip?"));
        assert!(parse_query("What's  My IP"));
        assert!(parse_query("whats my ip"));
        assert!(!parse_query("ip"));
        assert!(!parse_query("local ip"));
        let res = parse_response("public ip", r#"{"ip":"203.0.113.7"}"#).unwrap();
        assert_eq!(res.formatted_output, "203.0.113.7");
        assert_eq!(res.module, EvalModule::PublicIp);
        assert!(res.can_refresh_public_ip());
        assert!(parse_response("public ip", "{}").is_err());
        assert!(parse_response("public ip", r#"{"ip":"not-an-ip"}"#).is_err());
        assert!(parse_response("public ip", r#"{"ip":"203.0.113.7 extra"}"#).is_err());
    }

    #[test]
    fn live_intent_and_loading_placeholder_cover_public_ip() {
        use super::super::{LiveIntent, detect_intent, loading_placeholder};
        use crate::eval::EngineConfig;
        let config = EngineConfig::default();
        assert_eq!(
            detect_intent("public ip", &config),
            Some(LiveIntent::PublicIp)
        );
        assert_eq!(detect_intent("my ip", &config), Some(LiveIntent::PublicIp));
        let mut disabled = config.clone();
        disabled.enable_public_ip = false;
        assert_eq!(detect_intent("my ip", &disabled), None);
        assert_eq!(detect_intent("10 km to mi", &config), None);
        let loading = loading_placeholder("my ip", &LiveIntent::PublicIp);
        assert!(loading.is_loading());
        assert_eq!(loading.module, EvalModule::PublicIp);
    }
}
