use std::cmp::Ordering;

use unicode_normalization::UnicodeNormalization;

use crate::model::{ItemType, SearchHit, StoredItem};

pub(crate) fn normalize(input: &str) -> String {
    input
        .nfkc()
        .flat_map(char::to_lowercase)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn compact_alnum(input: &str) -> String {
    input
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0x20000..=0x2FA1F
            | 0x3040..=0x30FF
            | 0xAC00..=0xD7AF
    )
}

/// Optimal string alignment distance (Damerau-Levenshtein restricted to
/// adjacent transpositions), measured in Unicode scalar values.
pub fn damerau_levenshtein(a: &str, b: &str) -> usize {
    let left: Vec<char> = a.chars().collect();
    let right: Vec<char> = b.chars().collect();
    let cols = right.len() + 1;
    let mut matrix = vec![0usize; (left.len() + 1) * cols];

    for (i, row) in matrix.chunks_mut(cols).enumerate() {
        row[0] = i;
    }
    for j in 0..=right.len() {
        matrix[j] = j;
    }

    for i in 1..=left.len() {
        for j in 1..=right.len() {
            let substitution = usize::from(left[i - 1] != right[j - 1]);
            let mut cost = (matrix[(i - 1) * cols + j] + 1)
                .min(matrix[i * cols + j - 1] + 1)
                .min(matrix[(i - 1) * cols + j - 1] + substitution);
            if i > 1 && j > 1 && left[i - 1] == right[j - 2] && left[i - 2] == right[j - 1] {
                cost = cost.min(matrix[(i - 2) * cols + j - 2] + 1);
            }
            matrix[i * cols + j] = cost;
        }
    }
    matrix[left.len() * cols + right.len()]
}

fn typo_budget(length: usize) -> usize {
    match length {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    }
}

fn token_matches(token: &str, raw_haystack: &str) -> Option<f64> {
    let haystack = normalize(raw_haystack);
    if token.is_empty() || haystack.is_empty() {
        return None;
    }
    if haystack == token {
        return Some(1.0);
    }
    if haystack.starts_with(token) {
        return Some(0.93);
    }
    if haystack.contains(token) {
        return Some(0.82);
    }

    let query_compact = compact_alnum(token);
    let haystack_compact = compact_alnum(&haystack);
    if !query_compact.is_empty() && haystack_compact.contains(&query_compact) {
        return Some(0.78);
    }

    let segments: Vec<&str> = token
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|part| part.chars().count() >= 4 && !part.chars().any(is_cjk))
        .collect();
    if segments.is_empty() {
        return None;
    }

    let words: Vec<&str> = haystack
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect();
    if words.is_empty() {
        return None;
    }

    let mut total_penalty = 0usize;
    for segment in segments {
        let budget = typo_budget(segment.chars().count());
        let best = words
            .iter()
            .map(|word| damerau_levenshtein(segment, word))
            .min()?;
        if best > budget {
            return None;
        }
        total_penalty += best;
    }
    Some((0.72 - 0.08 * total_penalty as f64).max(0.45))
}

fn score_field(token: &str, label: &str, value: &str) -> Option<f64> {
    let label_match = token_matches(token, label).map(|score| score * 0.82);
    let value_match = token_matches(token, value);
    match (label_match, value_match) {
        (Some(label), Some(value)) => Some(label.max(value)),
        (Some(label), None) => Some(label),
        (None, Some(value)) => Some(value),
        (None, None) => None,
    }
}

fn matches_item(item: &StoredItem, token: &str) -> Option<(f64, Vec<String>, bool)> {
    let mut score = 0.0f64;
    let mut fields = Vec::new();
    let mut secret_matched = false;

    if let Some(value) = token_matches(token, &item.title) {
        score += value * 110.0;
        fields.push("标题".to_string());
    }
    for tag in &item.tags {
        if let Some(value) = token_matches(token, tag) {
            score += value * 78.0;
            fields.push(format!("标签 · {tag}"));
        }
    }
    for field in &item.fields {
        if let Some(value) = score_field(token, &field.label, &field.value) {
            if field.secret {
                score += value * 24.0;
                fields.push(format!("凭据 · {}", field.label));
                secret_matched = true;
            } else {
                score += value * 64.0;
                fields.push(field.label.clone());
            }
        }
    }
    if let Some(value) = token_matches(token, &item.body) {
        score += value * 28.0;
        fields.push("正文".to_string());
    }

    if fields.is_empty() {
        None
    } else {
        Some((score, fields, secret_matched))
    }
}

pub(crate) fn search_entries(
    entries: &[(StoredItem, usize)],
    query: &str,
    type_filter: Option<ItemType>,
) -> Vec<SearchHit> {
    let normalized = normalize(query);
    let tokens: Vec<&str> = normalized.split_whitespace().collect();
    let mut hits = Vec::new();

    for (item, conflict_count) in entries {
        if type_filter.is_some_and(|wanted| item.item_type != wanted) {
            continue;
        }
        if tokens.is_empty() {
            hits.push(SearchHit {
                item: item.to_summary(*conflict_count),
                score: 0.0,
                matched_fields: Vec::new(),
                secret_matched: false,
            });
            continue;
        }

        let mut total = 0.0;
        let mut matched_fields = Vec::new();
        let mut secret_matched = false;
        let mut all_tokens_match = true;
        for token in &tokens {
            match matches_item(item, token) {
                Some((score, mut fields, secret)) => {
                    total += score;
                    secret_matched |= secret;
                    matched_fields.append(&mut fields);
                }
                None => {
                    all_tokens_match = false;
                    break;
                }
            }
        }
        if !all_tokens_match {
            continue;
        }

        matched_fields.sort();
        matched_fields.dedup();
        if item.pinned {
            total += 8.0;
        }
        // Small recency boost, bounded to avoid letting old matches outrank
        // strong field relevance.
        let age_days = (now_millis().saturating_sub(item.updated_at) / 86_400_000) as f64;
        total += 6.0 / (1.0 + age_days / 14.0);

        hits.push(SearchHit {
            item: item.to_summary(*conflict_count),
            score: (total * 100.0).round() / 100.0,
            matched_fields,
            secret_matched,
        });
    }

    hits.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(Ordering::Equal)
            .then_with(|| b.item.pinned.cmp(&a.item.pinned))
            .then_with(|| b.item.updated_at.cmp(&a.item.updated_at))
            .then_with(|| a.item.id.cmp(&b.item.id))
    });
    hits
}

fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FieldInput, ItemInput};

    fn item(title: &str, body: &str) -> StoredItem {
        StoredItem {
            id: "id".into(),
            item_type: ItemType::Note,
            title: title.into(),
            body: body.into(),
            tags: vec![],
            pinned: false,
            fields: vec![],
            version: 1,
            created_at: 1,
            updated_at: 1,
            updated_by: "device".into(),
            deleted: false,
        }
    }

    #[test]
    fn damerau_distance_handles_adjacent_transposition() {
        assert_eq!(damerau_levenshtein("gogle", "google"), 1);
        assert_eq!(damerau_levenshtein("exmple", "example"), 1);
        assert_eq!(damerau_levenshtein("prod", "prd"), 1);
        assert_eq!(damerau_levenshtein("数据库", "数据"), 1);
    }

    #[test]
    fn fuzzy_latin_and_substring_cjk_match() {
        let docs = vec![
            (item("生产数据库说明", "PostgreSQL cluster"), 0),
            (item("办公室 Wi-Fi", "password hint"), 0),
        ];
        let first = search_entries(&docs, "数据库", None);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].item.title, "生产数据库说明");

        let typo = search_entries(&docs, "postgrseql", None);
        assert_eq!(typo.len(), 1);
        assert!(!typo[0].secret_matched);
    }

    #[test]
    fn search_handles_host_ip_url_and_all_terms() {
        let mut host = item("srv-prod-01", "");
        host.item_type = ItemType::Host;
        host.fields = vec![crate::model::StoredField {
            id: "f".into(),
            label: "IP".into(),
            value: "10.20.30.40".into(),
            secret: false,
        }];
        let mut url = item("Grafana", "https://grafana.example.com/d/prd");
        url.item_type = ItemType::Url;
        let docs = vec![(host, 0), (url, 0)];

        assert_eq!(search_entries(&docs, "10.20.30.40", None).len(), 1);
        assert_eq!(search_entries(&docs, "grafna example", None).len(), 1);
        assert!(search_entries(&docs, "grafana missing", None).is_empty());
        assert!(search_entries(&docs, "srv", Some(ItemType::Url)).is_empty());
    }

    #[test]
    fn secret_value_is_searchable_but_never_in_hit_fields() {
        let mut secret = item("数据库", "");
        secret.fields = vec![crate::model::StoredField {
            id: "secret".into(),
            label: "密码".into(),
            value: "S3cr3t-Token".into(),
            secret: true,
        }];
        let docs = vec![(secret, 1)];
        let hit = search_entries(&docs, "s3cr3t", None);
        assert_eq!(hit.len(), 1);
        assert!(hit[0].secret_matched);
        assert_eq!(hit[0].item.conflict_count, 1);
        let serialized = serde_json::to_string(&hit).unwrap();
        assert!(!serialized.contains("S3cr3t-Token"));
        let _ = ItemInput {
            fields: vec![FieldInput {
                id: None,
                label: "密码".into(),
                value: None,
                secret: true,
            }],
            ..Default::default()
        };
    }
}
