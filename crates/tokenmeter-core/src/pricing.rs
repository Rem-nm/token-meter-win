use crate::save_json;
use anyhow::{ensure, Result};
use serde::{
    de::{self, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor},
    Deserialize,
};
use std::{collections::BTreeMap, fmt, io::Read, path::Path, sync::RwLock, time::Duration};

const URL: &str =
    "https://raw.githubusercontent.com/BerriAI/litellm/main/model_prices_and_context_window.json";
const MAX_BYTES: u64 = 32 * 1024 * 1024;
const CACHE_FILE: &str = "litellm_prices_compact.json";
const LEGACY_CACHE_FILE: &str = "litellm_prices.json";

type CompactPrices = BTreeMap<Box<str>, [f32; 4]>;
static DYNAMIC: RwLock<Option<CompactPrices>> = RwLock::new(None);

/// Tolerant optional f64 that cleanly skips non-numeric values (e.g. LiteLLM's `sample_spec`).
struct OptF64(Option<f64>);

impl<'de> Deserialize<'de> for OptF64 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = OptF64;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an optional float")
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> std::result::Result<Self::Value, E> {
                Ok(OptF64(Some(v)))
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> std::result::Result<Self::Value, E> {
                Ok(OptF64(Some(v as f64)))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> std::result::Result<Self::Value, E> {
                Ok(OptF64(Some(v as f64)))
            }
            fn visit_unit<E: de::Error>(self) -> std::result::Result<Self::Value, E> {
                Ok(OptF64(None))
            }
            fn visit_none<E: de::Error>(self) -> std::result::Result<Self::Value, E> {
                Ok(OptF64(None))
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> std::result::Result<Self::Value, E> {
                Ok(OptF64(None))
            }
            fn visit_str<E: de::Error>(self, _: &str) -> std::result::Result<Self::Value, E> {
                Ok(OptF64(None))
            }
            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(OptF64(None))
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(OptF64(None))
            }
        }
        deserializer.deserialize_any(V)
    }
}

/// Parses a single LiteLLM model entry, extracting only 4 price fields and skipping all others
/// via `IgnoredAny` (zero heap allocation for unused metadata).
struct RawModelEntry(Option<[f32; 4]>);

impl<'de> Deserialize<'de> for RawModelEntry {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct EntryVisitor;
        impl<'de> Visitor<'de> for EntryVisitor {
            type Value = RawModelEntry;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a model pricing object")
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                let mut input = None;
                let mut read = None;
                let mut write = None;
                let mut output = None;
                while let Some(field) = map.next_key::<String>()? {
                    match field.as_str() {
                        "input_cost_per_token" => input = map.next_value::<OptF64>()?.0,
                        "cache_read_input_token_cost" => read = map.next_value::<OptF64>()?.0,
                        "cache_creation_input_token_cost" => write = map.next_value::<OptF64>()?.0,
                        "output_cost_per_token" => output = map.next_value::<OptF64>()?.0,
                        _ => {
                            let _ = map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                let valid = |v: f64| v.is_finite() && v >= 0.;
                let (Some(i), Some(o)) = (input, output) else {
                    return Ok(RawModelEntry(None));
                };
                if !valid(i)
                    || !valid(o)
                    || (i <= 0. && o <= 0.)
                    || !read.is_none_or(valid)
                    || !write.is_none_or(valid)
                {
                    return Ok(RawModelEntry(None));
                }
                let rates = [
                    (i * 1e6) as f32,
                    (read.unwrap_or(i) * 1e6) as f32,
                    (write.unwrap_or(i) * 1e6) as f32,
                    (o * 1e6) as f32,
                ];
                Ok(RawModelEntry(
                    rates.iter().all(|v| v.is_finite() && *v >= 0.).then_some(rates),
                ))
            }
            fn visit_unit<E: de::Error>(self) -> std::result::Result<Self::Value, E> {
                Ok(RawModelEntry(None))
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> std::result::Result<Self::Value, E> {
                Ok(RawModelEntry(None))
            }
            fn visit_i64<E: de::Error>(self, _: i64) -> std::result::Result<Self::Value, E> {
                Ok(RawModelEntry(None))
            }
            fn visit_u64<E: de::Error>(self, _: u64) -> std::result::Result<Self::Value, E> {
                Ok(RawModelEntry(None))
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> std::result::Result<Self::Value, E> {
                Ok(RawModelEntry(None))
            }
            fn visit_str<E: de::Error>(self, _: &str) -> std::result::Result<Self::Value, E> {
                Ok(RawModelEntry(None))
            }
            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(RawModelEntry(None))
            }
        }
        deserializer.deserialize_any(EntryVisitor)
    }
}

/// Streams the top-level LiteLLM JSON object entry-by-entry without building a
/// multi-megabyte `serde_json::Value` DOM tree in memory.
struct StreamingLiteLlm(CompactPrices);

impl<'de> Deserialize<'de> for StreamingLiteLlm {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct MapVisitor;
        impl<'de> Visitor<'de> for MapVisitor {
            type Value = StreamingLiteLlm;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a LiteLLM model pricing JSON object")
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                let mut out = CompactPrices::new();
                while let Some((key, entry)) = map.next_entry::<String, RawModelEntry>()? {
                    if let Some(rates) = entry.0 {
                        let norm = key.trim().to_ascii_lowercase();
                        if !norm.is_empty() {
                            out.insert(norm.into_boxed_str(), rates);
                        }
                    }
                }
                Ok(StreamingLiteLlm(out))
            }
        }
        deserializer.deserialize_map(MapVisitor)
    }
}

/// Also handles compact `[f32; 4]` cache entries without any intermediate DOM.
struct CompactCache(CompactPrices);

impl<'de> Deserialize<'de> for CompactCache {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct CacheVisitor;
        impl<'de> Visitor<'de> for CacheVisitor {
            type Value = CompactCache;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a compact pricing cache map")
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                let mut out = CompactPrices::new();
                while let Some((key, rates)) = map.next_entry::<String, [f32; 4]>()? {
                    if rates.iter().all(|v| v.is_finite() && *v >= 0.)
                        && (rates[0] > 0. || rates[3] > 0.)
                    {
                        let norm = key.trim().to_ascii_lowercase();
                        if !norm.is_empty() {
                            out.insert(norm.into_boxed_str(), rates);
                        }
                    }
                }
                if out.is_empty() {
                    return Err(de::Error::custom("empty compact pricing cache"));
                }
                Ok(CompactCache(out))
            }
        }
        deserializer.deserialize_map(CacheVisitor)
    }
}

fn parse_litellm(reader: impl Read) -> Result<CompactPrices> {
    let parsed: StreamingLiteLlm = serde_json::from_reader(reader.take(MAX_BYTES))?;
    ensure!(!parsed.0.is_empty(), "价格表为空");
    Ok(parsed.0)
}

fn parse_compact(reader: impl Read) -> Result<CompactPrices> {
    let parsed: CompactCache = serde_json::from_reader(reader.take(4 * 1024 * 1024))?;
    ensure!(!parsed.0.is_empty(), "价格表为空");
    Ok(parsed.0)
}

fn is_fresh(file: &std::fs::File) -> bool {
    file.metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < Duration::from_secs(86400))
}

/// Run on the background worker only. Retain stale prices during an outage.
pub fn refresh_prices(dir: &Path) -> Result<()> {
    let compact_path = dir.join(CACHE_FILE);
    let legacy_path = dir.join(LEGACY_CACHE_FILE);
    let install = |prices| *DYNAMIC.write().unwrap() = Some(prices);

    if let Ok(file) = std::fs::File::open(&compact_path) {
        let fresh = is_fresh(&file);
        if let Ok(prices) = parse_compact(std::io::BufReader::new(file)) {
            install(prices);
            let _ = std::fs::remove_file(&legacy_path);
            if fresh {
                return Ok(());
            }
        }
    } else if let Ok(file) = std::fs::File::open(&legacy_path) {
        let fresh = is_fresh(&file);
        if let Ok(prices) = parse_litellm(std::io::BufReader::new(file)) {
            let _ = save_json(&compact_path, &prices);
            let _ = std::fs::remove_file(&legacy_path);
            install(prices);
            if fresh {
                return Ok(());
            }
        }
    }

    let response = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .build()?
        .get(URL)
        .send()?
        .error_for_status()?;
    let prices = parse_litellm(std::io::BufReader::new(response))?;
    save_json(&compact_path, &prices)?;
    let _ = std::fs::remove_file(&legacy_path);
    install(prices);
    Ok(())
}

fn strip_date_suffix(name: &str) -> Option<&str> {
    if let Some((base, suffix)) = name.rsplit_once('@') {
        if suffix.len() == 8 && suffix.bytes().all(|b| b.is_ascii_digit()) {
            return Some(base);
        }
    }
    let bytes = name.as_bytes();
    // -YYYYMMDD
    if bytes.len() > 9
        && bytes[bytes.len() - 9] == b'-'
        && bytes[bytes.len() - 8..].iter().all(u8::is_ascii_digit)
    {
        return Some(&name[..bytes.len() - 9]);
    }
    // -YYYY-MM-DD
    if bytes.len() > 11
        && bytes[bytes.len() - 11] == b'-'
        && bytes[bytes.len() - 6] == b'-'
        && bytes[bytes.len() - 3] == b'-'
        && bytes[bytes.len() - 10..bytes.len() - 6]
            .iter()
            .all(u8::is_ascii_digit)
        && bytes[bytes.len() - 5..bytes.len() - 3]
            .iter()
            .all(u8::is_ascii_digit)
        && bytes[bytes.len() - 2..].iter().all(u8::is_ascii_digit)
    {
        return Some(&name[..bytes.len() - 11]);
    }
    None
}

fn lookup_in(prices: &CompactPrices, raw: &str) -> Option<[f64; 4]> {
    let to_f64 = |v: &[f32; 4]| [v[0] as f64, v[1] as f64, v[2] as f64, v[3] as f64];
    let norm = raw.trim().to_ascii_lowercase();
    if norm.is_empty() {
        return None;
    }
    if let Some(v) = prices.get(norm.as_str()) {
        return Some(to_f64(v));
    }
    let bare = norm.rsplit('/').next().unwrap_or(norm.as_str());
    let mut candidates = Vec::with_capacity(4);
    candidates.push(bare);
    if let Some(stripped) = strip_date_suffix(bare) {
        candidates.push(stripped);
    }
    if norm != bare {
        if let Some(stripped) = strip_date_suffix(&norm) {
            candidates.push(stripped);
        }
    }
    for cand in &candidates {
        if let Some(v) = prices.get(*cand) {
            return Some(to_f64(v));
        }
    }
    const PREFIXES: &[&str] = &[
        "openai/",
        "anthropic/",
        "gemini/",
        "google/",
        "deepseek/",
        "qwen/",
        "dashscope/",
        "moonshot/",
        "xai/",
        "mistral/",
        "vertex_ai/",
        "openrouter/",
    ];
    for cand in &candidates {
        for prefix in PREFIXES {
            let key = format!("{prefix}{cand}");
            if let Some(v) = prices.get(key.as_str()) {
                return Some(to_f64(v));
            }
        }
    }
    None
}

pub(crate) fn lookup(model: &str) -> Option<[f64; 4]> {
    let guard = DYNAMIC.read().unwrap();
    let prices = guard.as_ref()?;
    lookup_in(prices, model)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cached_litellm_prices_and_offline_fallback() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(LEGACY_CACHE_FILE),
            r#"{"sample_spec":{"input_cost_per_token":"float","output_cost_per_token":null,"nested":{"a":[1,2]}},"comment":"ignored","example-model":{"input_cost_per_token":0.000002,"cache_read_input_token_cost":0.0000005,"output_cost_per_token":0.000007,"extra_field":{"nested":[1,2,3]}},"anthropic/claude-sonnet-4-5":{"input_cost_per_token":0.000003,"cache_read_input_token_cost":0.0000003,"cache_creation_input_token_cost":0.00000375,"output_cost_per_token":0.000015},"bad":{"input_cost_per_token":-1}}"#,
        )
        .unwrap();
        refresh_prices(dir.path()).unwrap();
        assert!(!dir.path().join(LEGACY_CACHE_FILE).exists());
        assert!(dir.path().join(CACHE_FILE).exists());
        assert_eq!(lookup("example-model"), Some([2., 0.5, 2., 7.]));
        let claude = lookup("claude-sonnet-4-5-20250929").unwrap();
        assert!((claude[0] - 3.).abs() < 1e-5);
        assert!((claude[1] - 0.3).abs() < 1e-5);
        assert!((claude[2] - 3.75).abs() < 1e-5);
        assert!((claude[3] - 15.).abs() < 1e-5);
        assert_eq!(lookup("bad"), None);
        assert!(parse_litellm(&b"{}"[..]).is_err());
        assert_eq!(crate::summary::rates("gpt-6"), [2.5, 0.25, 2.5, 15.]);
    }
}
