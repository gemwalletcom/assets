use std::time::Duration;

use ::config::{Config, ConfigError, Environment, File};
use primitives::ImageType;
use serde::Deserialize;
use serde_serializers::duration;

#[derive(Debug, Deserialize, Clone)]
pub struct ImgDownloaderConfig {
    pub folder: String,
    #[serde(deserialize_with = "duration::deserialize")]
    pub delay: Duration,
    pub image: ImageConfig,
    pub coingecko: CoingeckoConfig,
    pub coinmarketcap: CoinMarketCapConfig,
    pub jupiter: JupiterConfig,
    pub dexscreener: DexScreenerConfig,
    pub hyperliquid: HyperliquidConfig,
    pub wallet: WalletConfig,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ImageConfig {
    pub size: u32,
    pub asset_types: Vec<ImageType>,
    pub types: Vec<ImageType>,
    pub request: ImageRequestConfig,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ImageRequestConfig {
    #[serde(deserialize_with = "duration::deserialize")]
    pub timeout: Duration,
    pub retries: usize,
}

#[derive(Debug, Deserialize, Clone)]
pub struct CoingeckoConfig {
    pub url: String,
    pub key: KeyConfig,
    pub top: TopConfig,
}

#[derive(Debug, Deserialize, Clone)]
pub struct CoinMarketCapConfig {
    pub url: String,
    pub key: KeyConfig,
    pub top: TopConfig,
    pub trending: TopConfig,
}

#[derive(Debug, Deserialize, Clone)]
pub struct JupiterConfig {
    pub key: KeyConfig,
    pub top: TopConfig,
    pub trending: TrendingConfig,
}

#[derive(Debug, Deserialize, Clone)]
pub struct KeyConfig {
    pub secret: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct DexScreenerConfig {
    pub top: TopConfig,
    pub trending: TopConfig,
}

#[derive(Debug, Deserialize, Clone)]
pub struct HyperliquidConfig {
    pub url: String,
    pub top: TopConfig,
    pub trending: TopConfig,
}

#[derive(Debug, Deserialize, Clone)]
pub struct WalletConfig {
    pub url: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct TopConfig {
    pub count: usize,
}

#[derive(Debug, Deserialize, Clone)]
pub struct TrendingConfig {
    pub count: usize,
    pub interval: String,
}

impl ImgDownloaderConfig {
    pub fn load() -> Result<Self, ConfigError> {
        Self::load_with(Environment::default())
    }

    // The environment variable named after a value's path overrides it, such as COINGECKO_TOP_COUNT for coingecko.top.count; an empty one is ignored.
    fn load_with(environment: Environment) -> Result<Self, ConfigError> {
        Config::builder().add_source(File::with_name("config.yml")).add_source(environment.separator("_").ignore_empty(true)).build()?.try_deserialize()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_load_downloads_every_asset_type() {
        let config = ImgDownloaderConfig::load().unwrap();

        assert!(config.image.asset_types.iter().all(|image_type| config.image.types.contains(image_type)));
    }

    #[test]
    fn test_load_overrides_values_from_environment() {
        let variables = [("COINGECKO_KEY_SECRET", "key"), ("COINGECKO_TOP_COUNT", "7"), ("DELAY", "")];
        let variables = variables.map(|(name, value)| (name.to_string(), value.to_string())).into_iter().collect();

        let config = ImgDownloaderConfig::load_with(Environment::default().source(Some(variables))).unwrap();

        assert_eq!(config.coingecko.key.secret, "key");
        assert_eq!(config.coingecko.top.count, 7);
        assert_eq!(config.delay, Duration::from_secs(1));
    }
}
