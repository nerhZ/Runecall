//! Keyless DNS record lookups via Google Public DNS JSON (DoH).

use crate::eval::concise::{command_text, normalize_phrase};
use crate::eval::live::http;
use crate::eval::{EvalModule, EvaluationResult};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RecordType {
    A,
    Aaaa,
    Cname,
    Mx,
    Ns,
    Txt,
    Srv,
    Caa,
    Soa,
}

impl RecordType {
    pub const fn as_str(self) -> &'static str {
        match self {
            RecordType::A => "A",
            RecordType::Aaaa => "AAAA",
            RecordType::Cname => "CNAME",
            RecordType::Mx => "MX",
            RecordType::Ns => "NS",
            RecordType::Txt => "TXT",
            RecordType::Srv => "SRV",
            RecordType::Caa => "CAA",
            RecordType::Soa => "SOA",
        }
    }

    const fn code(self) -> u16 {
        match self {
            RecordType::A => 1,
            RecordType::Ns => 2,
            RecordType::Cname => 5,
            RecordType::Soa => 6,
            RecordType::Mx => 15,
            RecordType::Txt => 16,
            RecordType::Aaaa => 28,
            RecordType::Srv => 33,
            RecordType::Caa => 257,
        }
    }

    fn from_token(token: &str) -> Option<Self> {
        match token {
            "a" => Some(RecordType::A),
            "aaaa" => Some(RecordType::Aaaa),
            "cname" => Some(RecordType::Cname),
            "mx" => Some(RecordType::Mx),
            "ns" => Some(RecordType::Ns),
            "txt" => Some(RecordType::Txt),
            "srv" => Some(RecordType::Srv),
            "caa" => Some(RecordType::Caa),
            "soa" => Some(RecordType::Soa),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DnsQuery {
    pub host: String,
    pub record_type: RecordType,
}

/// Parse `dns <domain>`, `dns <type> <domain>`, or `<type> <domain>` queries.
pub fn parse_query(input: &str) -> Option<DnsQuery> {
    let normalized = normalize_phrase(command_text(input));
    let tokens: Vec<&str> = normalized.split_whitespace().collect();
    if tokens.is_empty() {
        return None;
    }
    let first = tokens[0].to_ascii_lowercase();
    let (host_token, record_type) = if first == "dns" {
        match tokens.len() {
            2 => (tokens[1], RecordType::A),
            3 => (
                tokens[2],
                RecordType::from_token(&tokens[1].to_ascii_lowercase())?,
            ),
            _ => return None,
        }
    } else {
        if tokens.len() != 2 {
            return None;
        }
        let record_type = RecordType::from_token(&first)?;
        (tokens[1], record_type)
    };
    let host = normalize_host(host_token)?;
    Some(DnsQuery { host, record_type })
}

/// Fetch the requested DNS records from Google Public DNS (keyless DNS-over-HTTPS JSON).
pub fn fetch_dns(raw_query: &str, query: &DnsQuery) -> Result<EvaluationResult, String> {
    let encoded: String = url::form_urlencoded::byte_serialize(query.host.as_bytes()).collect();
    let url = format!(
        "https://dns.google/resolve?name={encoded}&type={}",
        query.record_type.as_str()
    );
    let raw = http::get_text(&url)?;
    parse_response(raw_query, query, &raw)
}

pub fn parse_response(
    raw_query: &str,
    query: &DnsQuery,
    raw: &str,
) -> Result<EvaluationResult, String> {
    let value: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid DNS JSON: {e}"))?;
    let status = value.get("Status").and_then(|v| v.as_u64()).unwrap_or(0);
    if status != 0 {
        return Err(match status {
            2 => format!("DNS lookup failed for {} (server failure)", query.host),
            3 => format!("Domain not found: {}", query.host),
            5 => format!("DNS lookup refused for {}", query.host),
            code => format!("DNS lookup failed for {} (status {code})", query.host),
        });
    }
    let mut records: Vec<String> = Vec::new();
    if let Some(answers) = value.get("Answer").and_then(|v| v.as_array()) {
        for answer in answers {
            let matches_type = answer.get("type").and_then(|v| v.as_u64())
                == Some(u64::from(query.record_type.code()));
            if !matches_type {
                continue;
            }
            if let Some(data) = answer.get("data").and_then(|v| v.as_str()) {
                let cleaned = clean_record_data(query.record_type, data);
                if !cleaned.is_empty() && !records.contains(&cleaned) {
                    records.push(cleaned);
                }
            }
        }
    }
    if records.is_empty() {
        return Err(format!(
            "No {} records found for {}",
            query.record_type.as_str(),
            query.host
        ));
    }
    let formatted_output = records.join(", ");
    let normalized_expression = if records.len() > 1 {
        format!(
            "{} · {} · {} records",
            query.host,
            query.record_type.as_str(),
            records.len()
        )
    } else {
        format!("{} · {}", query.host, query.record_type.as_str())
    };
    let copy_value = records.join("\n");
    Ok(EvaluationResult::new(
        EvalModule::Dns,
        raw_query,
        normalized_expression,
        formatted_output,
        copy_value,
        None,
        Vec::new(),
    ))
}

fn normalize_host(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('.');
    if trimmed.is_empty() || trimmed.len() > 253 || !trimmed.is_ascii() {
        return None;
    }
    let labels: Vec<&str> = trimmed.split('.').collect();
    if labels.len() < 2 {
        return None;
    }
    for (index, label) in labels.iter().enumerate() {
        if label.is_empty() || label.len() > 63 {
            return None;
        }
        if label.starts_with('-') || label.ends_with('-') {
            return None;
        }
        if !label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return None;
        }
        if index + 1 == labels.len() && !label.bytes().any(|b| b.is_ascii_alphabetic()) {
            return None;
        }
    }
    Some(trimmed.to_ascii_lowercase())
}

fn clean_record_data(record_type: RecordType, data: &str) -> String {
    let trimmed = data.trim();
    match record_type {
        RecordType::Mx => {
            if let Some((priority, target)) = trimmed.split_once(|c: char| c.is_whitespace()) {
                let target = target.trim().trim_end_matches('.');
                if !target.is_empty() {
                    return format!("{priority} {target}");
                }
            }
            trimmed.trim_end_matches('.').to_owned()
        }
        RecordType::Cname | RecordType::Ns | RecordType::Soa => {
            trimmed.trim_end_matches('.').to_owned()
        }
        _ => trimmed.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(host: &str, record_type: RecordType) -> DnsQuery {
        DnsQuery {
            host: host.to_owned(),
            record_type,
        }
    }

    #[test]
    fn parses_dns_queries_and_validates_hosts() {
        assert_eq!(
            parse_query("dns github.com"),
            Some(query("github.com", RecordType::A))
        );
        assert_eq!(
            parse_query("DNS  GitHub.COM. "),
            Some(query("github.com", RecordType::A))
        );
        assert_eq!(
            parse_query("mx example.com"),
            Some(query("example.com", RecordType::Mx))
        );
        assert_eq!(
            parse_query("dns aaaa example.com"),
            Some(query("example.com", RecordType::Aaaa))
        );
        assert_eq!(
            parse_query("txt _dmarc.example.com"),
            Some(query("_dmarc.example.com", RecordType::Txt))
        );
        assert_eq!(parse_query("dns"), None);
        assert_eq!(parse_query("dns not a host"), None);
        assert_eq!(parse_query("dns invalid"), None);
        assert_eq!(parse_query("dns example..com"), None);
        assert_eq!(parse_query("dns -bad.example.com"), None);
        assert_eq!(parse_query("dns 192.168.1.1"), None);
        assert_eq!(parse_query("mx"), None);
        assert_eq!(parse_query("mx notadomain"), None);
        assert_eq!(parse_query("cname github.com extra"), None);
    }

    #[test]
    fn parses_dns_responses_and_record_types() {
        let raw = r#"{"Status":0,"Answer":[{"name":"github.com.","type":1,"TTL":60,"data":"20.26.156.215"}]}"#;
        let res =
            parse_response("dns github.com", &query("github.com", RecordType::A), raw).unwrap();
        assert_eq!(res.module, EvalModule::Dns);
        assert_eq!(res.formatted_output, "20.26.156.215");
        assert_eq!(res.normalized_expression, "github.com · A");
        assert_eq!(res.copy_value, "20.26.156.215");

        let mx = r#"{"Status":0,"Answer":[{"type":5,"data":"mail.example.com."},{"type":15,"data":"10 smtp.example.com."},{"type":15,"data":"20 backup.example.com."}]}"#;
        let res =
            parse_response("mx example.com", &query("example.com", RecordType::Mx), mx).unwrap();
        assert_eq!(
            res.formatted_output,
            "10 smtp.example.com, 20 backup.example.com"
        );
        assert_eq!(res.normalized_expression, "example.com · MX · 2 records");
        assert_eq!(res.copy_value, "10 smtp.example.com\n20 backup.example.com");
    }

    #[test]
    fn reports_dns_errors_and_empty_answers() {
        let nx = parse_response(
            "dns missing.invalid",
            &query("missing.invalid", RecordType::A),
            r#"{"Status":3}"#,
        );
        assert!(nx.unwrap_err().contains("Domain not found"));

        let no_records = parse_response(
            "mx example.com",
            &query("example.com", RecordType::Mx),
            r#"{"Status":0,"Answer":[{"type":1,"data":"1.2.3.4"}]}"#,
        );
        assert!(no_records.unwrap_err().contains("No MX records found"));

        let server_fail = parse_response(
            "dns example.com",
            &query("example.com", RecordType::A),
            r#"{"Status":2}"#,
        );
        assert!(server_fail.unwrap_err().contains("server failure"));
        assert!(parse_response("dns x.com", &query("x.com", RecordType::A), "nope").is_err());
    }
}
