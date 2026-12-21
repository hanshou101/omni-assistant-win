use serde::{Deserialize, Serialize};

/// Exact ECMAScript `encodeURIComponent` implementation.
/// Unescaped characters: A-Z a-z 0-9 - _ . ! ~ * ' ( )
pub fn encode_uri_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        let b = *byte;
        let is_unreserved = b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
        if is_unreserved {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

const HEX: &[u8; 16] = b"0123456789ABCDEF";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum UrlExpansionOutcome {
    Ready {
        url: String,
        #[serde(rename = "encodedLen")]
        encoded_len: usize,
    },
    ExceedsLimit {
        #[serde(rename = "encodedLen")]
        encoded_len: usize,
        limit: usize,
        #[serde(rename = "rawChars")]
        raw_chars: usize,
        #[serde(rename = "truncatedChars")]
        truncated_chars: usize,
        #[serde(rename = "truncatedUrl")]
        truncated_url: String,
        #[serde(rename = "baseUrl")]
        base_url: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        fallback: Option<String>,
    },
}

/// Truncate `input` on UTF-8 char boundaries so `encode_uri_component(prefix).len() <= max_encoded_bytes`.
pub fn truncate_to_encoded_limit(input: &str, max_encoded_bytes: usize) -> (&str, usize) {
    let mut encoded_used = 0usize;
    let mut last_valid_idx = 0usize;
    let mut kept_chars = 0usize;

    for (idx, ch) in input.char_indices() {
        let mut buf = [0u8; 4];
        let s = ch.encode_utf8(&mut buf);
        let char_encoded_len: usize = s
            .as_bytes()
            .iter()
            .map(|&b| {
                if b.is_ascii_alphanumeric()
                    || matches!(
                        b,
                        b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
                    )
                {
                    1
                } else {
                    3
                }
            })
            .sum();

        if encoded_used + char_encoded_len > max_encoded_bytes {
            break;
        }
        encoded_used += char_encoded_len;
        last_valid_idx = idx + ch.len_utf8();
        kept_chars += 1;
    }

    (&input[..last_valid_idx], kept_chars)
}

/// Compute the clean blank/landing URL for a search template when copying text to clipboard
/// instead of putting it into the query string (strips empty trailing `&q=` / `?q=`).
pub fn base_url_for_template(template: &str) -> String {
    let raw = apply_placeholders(template, "", "", "", "");
    if let Some(stripped) = raw.strip_suffix("&q=") {
        return stripped.to_string();
    }
    if let Some(stripped) = raw.strip_suffix("?q=") {
        return stripped.to_string();
    }
    raw
}

/// True when the template interpolates user search text (`{{encoded_text}}`, `{{raw_text}}`, `{{text}}`).
pub fn template_uses_text(template: &str) -> bool {
    template.contains("{{encoded_text}}")
        || template.contains("{{raw_text}}")
        || template.contains("{{text}}")
}

/// Expand a declarative URL template with strict `encodeURIComponent` and explicit length guard.
/// NEVER silently drops text: returns `ExceedsLimit` when encoded payload exceeds `max_encoded_chars`.
pub fn expand_url_template(
    template: &str,
    raw_text: &str,
    raw_url: Option<&str>,
    max_encoded_chars: usize,
    fallback: Option<&str>,
) -> UrlExpansionOutcome {
    let encoded_text = encode_uri_component(raw_text);
    let url_str = raw_url.unwrap_or(raw_text);
    let encoded_url = encode_uri_component(url_str);

    let uses_encoded_text = template.contains("{{encoded_text}}");
    if uses_encoded_text && encoded_text.len() > max_encoded_chars {
        let (truncated, kept_chars) = truncate_to_encoded_limit(raw_text, max_encoded_chars);
        let truncated_encoded = encode_uri_component(truncated);
        let truncated_url = apply_placeholders(
            template,
            truncated,
            &truncated_encoded,
            url_str,
            &encoded_url,
        );
        let base_url = base_url_for_template(template);
        return UrlExpansionOutcome::ExceedsLimit {
            encoded_len: encoded_text.len(),
            limit: max_encoded_chars,
            raw_chars: raw_text.chars().count(),
            truncated_chars: kept_chars,
            truncated_url,
            base_url,
            fallback: fallback.map(ToString::to_string),
        };
    }

    let expanded = apply_placeholders(template, raw_text, &encoded_text, url_str, &encoded_url);
    UrlExpansionOutcome::Ready {
        url: expanded,
        encoded_len: encoded_text.len(),
    }
}

fn apply_placeholders(
    template: &str,
    raw_text: &str,
    encoded_text: &str,
    raw_url: &str,
    encoded_url: &str,
) -> String {
    template
        .replace("{{encoded_text}}", encoded_text)
        .replace("{{raw_text}}", raw_text)
        .replace("{{text}}", raw_text)
        .replace("{{encoded_url}}", encoded_url)
        .replace("{{url}}", raw_url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn encode_uri_component_matches_js_semantics() {
        assert_eq!(encode_uri_component("hello world"), "hello%20world");
        assert_eq!(
            encode_uri_component("a+b&c=d?e#f/g"),
            "a%2Bb%26c%3Dd%3Fe%23f%2Fg"
        );
        assert_eq!(encode_uri_component("Rust_2026-!~*'()"), "Rust_2026-!~*'()");
        assert_eq!(
            encode_uri_component("万能助手"),
            "%E4%B8%87%E8%83%BD%E5%8A%A9%E6%89%8B"
        );
    }

    #[test]
    fn google_udm50_expansion_works_and_never_silently_truncates() {
        let tpl = "https://www.google.com/search?udm=50&q={{encoded_text}}";
        match expand_url_template(
            tpl,
            "Rust Tauri v2 右键菜单",
            None,
            1800,
            Some("vlm_or_ai_bubble"),
        ) {
            UrlExpansionOutcome::Ready { url, .. } => {
                assert!(
                    url.starts_with("https://www.google.com/search?udm=50&q=Rust%20Tauri%20v2%20")
                );
                assert!(url.contains("%E5%8F%B3%E9%94%AE%E8%8F%9C%E5%8D%95"));
            }
            other => panic!("expected Ready, got {other:?}"),
        }

        let long_cjk = "测试超长中文文本内容".repeat(40); // 400 chars * 9 bytes = 3600 encoded bytes > 1800
        match expand_url_template(tpl, &long_cjk, None, 1800, Some("vlm_or_ai_bubble")) {
            UrlExpansionOutcome::ExceedsLimit {
                encoded_len,
                limit,
                truncated_chars,
                truncated_url,
                fallback,
                ..
            } => {
                assert_eq!(encoded_len, 3600);
                assert_eq!(limit, 1800);
                assert_eq!(truncated_chars, 200);
                assert!(truncated_url.starts_with("https://www.google.com/search?udm=50&q="));
                assert_eq!(fallback.as_deref(), Some("vlm_or_ai_bubble"));
            }
            other => panic!("expected ExceedsLimit, got {other:?}"),
        }
    }

    #[test]
    fn raw_text_and_text_placeholders_expand_identically() {
        let a = expand_url_template(
            "https://example.com/#{{raw_text}}",
            "hello",
            None,
            1800,
            None,
        );
        let b = expand_url_template("https://example.com/#{{text}}", "hello", None, 1800, None);
        assert_eq!(a, b);
        match a {
            UrlExpansionOutcome::Ready { url, .. } => assert_eq!(url, "https://example.com/#hello"),
            other => panic!("expected Ready, got {other:?}"),
        }
    }

    proptest! {
        #[test]
        fn encoded_output_only_contains_valid_uri_component_chars(input in "\\PC{0,120}") {
            let encoded = encode_uri_component(&input);
            let all_valid = encoded.bytes().all(|b| {
                b.is_ascii_alphanumeric()
                    || matches!(b, b'%' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')')
            });
            prop_assert!(all_valid);
        }

        #[test]
        fn truncation_always_respects_utf8_and_encoded_limit(
            input in "\\PC{0,250}",
            limit in 0usize..400usize,
        ) {
            let (prefix, kept) = truncate_to_encoded_limit(&input, limit);
            prop_assert_eq!(prefix.chars().count(), kept);
            let encoded = encode_uri_component(prefix);
            prop_assert!(encoded.len() <= limit);
            prop_assert!(input.starts_with(prefix));
        }

        #[test]
        fn expand_never_silently_drops_input(
            input in "\\PC{1,250}",
            limit in 10usize..300usize,
        ) {
            let tpl = "https://www.google.com/search?udm=50&q={{encoded_text}}";
            let encoded = encode_uri_component(&input);
            let outcome = expand_url_template(tpl, &input, None, limit, Some("vlm_or_ai_bubble"));
            if encoded.len() <= limit {
                match outcome {
                    UrlExpansionOutcome::Ready { url, encoded_len } => {
                        prop_assert_eq!(encoded_len, encoded.len());
                        prop_assert!(url.ends_with(&encoded));
                    }
                    _ => prop_assert!(false, "must be Ready within limit"),
                }
            } else {
                match outcome {
                    UrlExpansionOutcome::ExceedsLimit { encoded_len, limit: l, .. } => {
                        prop_assert_eq!(encoded_len, encoded.len());
                        prop_assert_eq!(l, limit);
                    }
                    _ => prop_assert!(false, "must signal ExceedsLimit above limit"),
                }
            }
        }
    }
}
