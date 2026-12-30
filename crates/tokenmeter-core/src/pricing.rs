use crate::save_json;
use anyhow::{ensure, Result};
use std::{io::Read, path::Path, sync::RwLock, time::Duration};
use tokscale_core::pricing::{litellm::PricingDataset, PricingService};

const URL: &str =
    "https://raw.githubusercontent.com/BerriAI/litellm/main/model_prices_and_context_window.json";
const MAX_BYTES: u64 = 32 * 1024 * 1024;
static DYNAMIC: RwLock<Option<PricingService>> = RwLock::new(None);

fn dataset(reader: impl Read) -> Result<PricingDataset> {
    let values: serde_json::Map<String, serde_json::Value> =
        serde_json::from_reader(reader.take(MAX_BYTES))?;
    let prices: PricingDataset = values
        .into_iter()
        .filter_map(|(id, value)| {
            let price: tokscale_core::pricing::litellm::ModelPricing =
                serde_json::from_value(value).ok()?;
            let valid = |v: f64| v.is_finite() && v >= 0.;
            let (input, output) = (price.input_cost_per_token?, price.output_cost_per_token?);
            (valid(input)
                && valid(output)
                && (input > 0. || output > 0.)
                && price.cache_read_input_token_cost.is_none_or(valid)
                && price.cache_creation_input_token_cost.is_none_or(valid))
            .then_some((id, price))
        })
        .collect();
    ensure!(!prices.is_empty(), "价格表为空");
    Ok(prices)
}

/// Run on the background worker only. Retain stale prices during an outage.
pub fn refresh_prices(dir: &Path) -> Result<()> {
    let path = dir.join("litellm_prices.json");
    let install =
        |prices| *DYNAMIC.write().unwrap() = Some(PricingService::new(prices, Default::default()));
    if let Ok(file) = std::fs::File::open(&path) {
        let fresh = file
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age < Duration::from_secs(86400));
        if let Ok(prices) = dataset(std::io::BufReader::new(file)) {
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
    let prices = dataset(std::io::BufReader::new(response))?;
    save_json(&path, &prices)?;
    install(prices);
    Ok(())
}

pub(crate) fn lookup(model: &str) -> Option<[f64; 4]> {
    let guard = DYNAMIC.read().unwrap();
    let service = guard.as_ref()?;
    let price = service.lookup_with_source(model, None)?.pricing;
    let input = price.input_cost_per_token?;
    Some(
        [
            input,
            price.cache_read_input_token_cost.unwrap_or(input),
            price.cache_creation_input_token_cost.unwrap_or(input),
            price.output_cost_per_token?,
        ]
        .map(|v| v * 1e6),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cached_litellm_prices_and_offline_fallback() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("litellm_prices.json"), r#"{"example-model":{"input_cost_per_token":0.000002,"cache_read_input_token_cost":0.0000005,"output_cost_per_token":0.000007},"bad":{"input_cost_per_token":-1}}"#).unwrap();
        refresh_prices(dir.path()).unwrap();
        assert_eq!(lookup("example-model"), Some([2., 0.5, 2., 7.]));
        assert_eq!(lookup("bad"), None);
        assert!(dataset(&b"{}"[..]).is_err());
        assert_eq!(crate::summary::rates("gpt-6"), [2.5, 0.25, 2.5, 15.]);
    }
}
