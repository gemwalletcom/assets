use std::{
    collections::HashMap,
    error::Error,
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};

use chain_primitives::format_token_id;
use coingecko::{CoinGeckoClient, client::USER_AGENT_VALUE, get_coingecko_platform_id_for_chain};
use coinmarketcap::CoinMarketCapClient;
use dexscreener::DexScreenerClient;
use gem_client::RemoteProviderConfig;
use gem_hypercore::rpc::client::HyperCoreClient;
use gem_reqwest::ReqwestClient;
use jupiter::JupiterClient;
use primitives::{Chain, ImageType};
use reqwest::{
    Client,
    header::{ACCEPT_LANGUAGE, HeaderMap, HeaderValue, USER_AGENT},
};
use tokio::time::sleep;

use crate::{
    cli_args::{Args, ImageMode, ImageSource},
    config::ImgDownloaderConfig,
    error::ImageDownloadError,
    image::download_image,
    providers::{CoinMarketCapProvider, CoingeckoProvider, DexScreenerProvider, HyperliquidProvider, ImageListProvider, ImageProvider, JupiterProvider, WalletClient, WalletProvider, model::AssetImage},
};

pub struct Downloader {
    folder: String,
    request: ImageRequest,
    http_client: Client,
    image_size: u32,
    supported_image_types: Vec<ImageType>,
    image_request_retries: usize,
    delay: Duration,
    icon_fallback: Option<WalletClient>,
}

struct PendingAssetImage {
    image: AssetImage,
    path: PathBuf,
}

enum ImageRequest {
    Asset { provider: Box<dyn ImageProvider>, id: String },
    List { provider: Box<dyn ImageListProvider>, mode: ImageMode },
}

impl ImageRequest {
    fn with_lists(provider: impl ImageListProvider + 'static, args: &Args) -> Self {
        if args.id.is_empty() {
            Self::List {
                provider: Box::new(provider),
                mode: args.mode,
            }
        } else {
            Self::Asset {
                provider: Box::new(provider),
                id: args.id.clone(),
            }
        }
    }
}

impl Downloader {
    pub fn new(args: Args, img_config: ImgDownloaderConfig) -> Result<Self, Box<dyn Error + Send + Sync>> {
        let folder = args.folder.clone().unwrap_or(img_config.folder);
        let http_client = Self::build_http_client(img_config.image.request.timeout)?;
        let request = match args.source {
            ImageSource::Coingecko => {
                let client = CoinGeckoClient::new(RemoteProviderConfig {
                    url: img_config.coingecko.url.clone(),
                    key: img_config.coingecko.key.secret.clone(),
                });
                ImageRequest::with_lists(CoingeckoProvider::new(client, img_config.coingecko), &args)
            }
            ImageSource::Coinmarketcap => {
                let provider_config = RemoteProviderConfig {
                    url: img_config.coinmarketcap.url.clone(),
                    key: img_config.coinmarketcap.key.secret.clone(),
                };
                let client = CoinMarketCapClient::new_with_reqwest_client(http_client.clone(), provider_config);
                ImageRequest::with_lists(CoinMarketCapProvider::new(client, img_config.coinmarketcap), &args)
            }
            ImageSource::Jupiter => {
                let client = JupiterClient::new_with_reqwest_client_and_api_key(http_client.clone(), img_config.jupiter.key.secret.clone());
                ImageRequest::with_lists(JupiterProvider::new(client, img_config.jupiter), &args)
            }
            ImageSource::Dexscreener => ImageRequest::with_lists(DexScreenerProvider::new(DexScreenerClient::new_with_reqwest_client(http_client.clone()), img_config.dexscreener), &args),
            ImageSource::Hyperliquid => {
                let client = HyperCoreClient::new(ReqwestClient::new(img_config.hyperliquid.url.clone(), http_client.clone()));
                ImageRequest::with_lists(HyperliquidProvider::new(client, img_config.hyperliquid), &args)
            }
            ImageSource::Wallet => {
                let client = WalletClient::new_with_reqwest_client(http_client.clone(), img_config.wallet.url.clone());
                let jupiter_client = JupiterClient::new_with_reqwest_client_and_api_key(http_client.clone(), img_config.jupiter.key.secret.clone());
                ImageRequest::with_lists(WalletProvider::new(client, JupiterProvider::new(jupiter_client, img_config.jupiter)), &args)
            }
        };
        let icon_fallback = matches!(args.source, ImageSource::Jupiter | ImageSource::Wallet).then(|| WalletClient::new_with_reqwest_client(http_client.clone(), img_config.wallet.url.clone()));
        Ok(Self {
            folder,
            request,
            http_client,
            image_size: img_config.image.size,
            supported_image_types: img_config.image.types,
            image_request_retries: img_config.image.request.retries,
            delay: img_config.delay,
            icon_fallback,
        })
    }

    fn build_http_client(timeout: Duration) -> Result<Client, reqwest::Error> {
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static(USER_AGENT_VALUE));
        headers.insert(ACCEPT_LANGUAGE, HeaderValue::from_static("en-US,en;q=0.9"));
        gem_reqwest::builder().default_headers(headers).timeout(timeout).redirect(reqwest::redirect::Policy::limited(3)).build()
    }

    pub async fn start(&self) -> Result<(), Box<dyn Error + Send + Sync>> {
        println!("image downloader start folder={}", self.folder);
        let folder = Path::new(&self.folder);
        fs::create_dir_all(folder)?;

        let images = match &self.request {
            ImageRequest::Asset { provider, id } => provider.get_asset_images(id).await?,
            ImageRequest::List { provider, mode } => match mode {
                ImageMode::Top => provider.get_top_asset_images().await?,
                ImageMode::Trending => provider.get_trending_asset_images().await?,
            },
        };
        self.download_asset_images(Self::supported_token_images(images), folder).await
    }

    async fn download_asset_images(&self, images: Vec<AssetImage>, folder: &Path) -> Result<(), Box<dyn Error + Send + Sync>> {
        let total = images.len();
        let mut existing = 0;
        let mut unsupported = 0;
        let mut pending: Vec<PendingAssetImage> = Vec::new();

        for image in images {
            let Some(pending_image) = Self::pending_asset_image(image.clone(), folder) else {
                eprintln!("image unsupported error=token id not formattable chain={} token_id={} url={}", image.chain, image.token_id, image.image_url);
                unsupported += 1;
                continue;
            };
            if pending_image.path.exists() {
                existing += 1;
            } else {
                pending.push(pending_image);
            }
        }

        println!("image downloader summary available={total} existing={existing} pending={} unsupported={unsupported}", pending.len());

        let pending_count = pending.len();
        let mut images_by_url: HashMap<String, Vec<u8>> = HashMap::new();
        for (index, pending_image) in pending.into_iter().enumerate() {
            let image = &pending_image.image;
            println!("download image index={} total={pending_count} chain={} token_id={} url={}", index + 1, image.chain, image.token_id, image.image_url);
            let image_downloaded = match self.download_asset_image(&pending_image, &mut images_by_url).await {
                Ok(image_downloaded) => image_downloaded,
                Err(error) => {
                    let outcome = if error.downcast_ref::<ImageDownloadError>().is_some() { "skipped" } else { "failed" };
                    eprintln!("image download {outcome} error={error} chain={} token_id={} url={}", image.chain, image.token_id, image.image_url);
                    false
                }
            };
            if image_downloaded && index + 1 < pending_count {
                sleep(self.delay).await;
            }
        }
        Ok(())
    }

    async fn download_asset_image(&self, pending_image: &PendingAssetImage, images_by_url: &mut HashMap<String, Vec<u8>>) -> Result<bool, Box<dyn Error + Send + Sync>> {
        let mut image_downloaded = !images_by_url.contains_key(&pending_image.image.image_url);
        let image_url = match self.download_bytes(&pending_image.image.image_url, images_by_url).await {
            Ok(()) => pending_image.image.image_url.clone(),
            Err(error) => {
                let Some(fallback_url) = self.fallback_image_url(&pending_image.image).await else {
                    return Err(error);
                };
                println!("image fallback chain={} token_id={} error={error} url={fallback_url}", pending_image.image.chain, pending_image.image.token_id);
                self.download_bytes(&fallback_url, images_by_url).await?;
                image_downloaded = true;
                fallback_url
            }
        };
        let bytes = images_by_url.get(&image_url).ok_or("image not cached")?;
        let image_folder = pending_image.path.parent().ok_or("invalid image folder")?;
        fs::create_dir_all(image_folder)?;
        let mut file = fs::File::create(&pending_image.path)?;
        file.write_all(bytes)?;
        Ok(image_downloaded)
    }

    async fn download_bytes(&self, url: &str, images_by_url: &mut HashMap<String, Vec<u8>>) -> Result<(), Box<dyn Error + Send + Sync>> {
        if images_by_url.contains_key(url) {
            return Ok(());
        }
        let bytes = download_image(&self.http_client, url, self.image_size, self.image_request_retries, &self.supported_image_types).await?;
        images_by_url.insert(url.to_string(), bytes);
        Ok(())
    }

    async fn fallback_image_url(&self, image: &AssetImage) -> Option<String> {
        let platform = get_coingecko_platform_id_for_chain(image.chain)?;
        let coin = self.icon_fallback.as_ref()?.get_coin_by_contract(platform, &image.token_id).await.ok()?;
        coin.image.large.filter(|url| !url.is_empty())
    }

    // Providers also list tokens on chains the wallet has deprecated or shows no tokens on, and those logos are not kept here.
    fn supported_token_images(images: Vec<AssetImage>) -> Vec<AssetImage> {
        images.into_iter().filter(|image| !image.chain.is_deprecated() && image.chain.default_asset_type().is_some()).collect()
    }

    fn provider_token_id(chain: Chain, token_id: String) -> String {
        match chain {
            Chain::Stellar => match token_id.split_once('-') {
                Some((symbol, issuer)) if !symbol.is_empty() && issuer.len() == 56 && issuer.starts_with('G') => format!("{issuer}::{}", symbol.to_uppercase()),
                _ => token_id,
            },
            _ => token_id,
        }
    }

    fn pending_asset_image(mut image: AssetImage, folder: &Path) -> Option<PendingAssetImage> {
        image.token_id = format_token_id(image.chain, Self::provider_token_id(image.chain, image.token_id))?;
        let path = folder.join(image.chain.to_string()).join("assets").join(&image.token_id).join("logo.png");
        Some(PendingAssetImage { image, path })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use primitives::Chain;

    fn args_for(source: ImageSource) -> Args {
        Args {
            command: None,
            source,
            mode: ImageMode::Top,
            folder: None,
            id: String::new(),
        }
    }

    #[test]
    fn test_icon_fallback_builds_for_jupiter_and_wallet_only() {
        let config = ImgDownloaderConfig::load().unwrap();

        let jupiter = Downloader::new(args_for(ImageSource::Jupiter), config.clone()).unwrap();
        let wallet = Downloader::new(args_for(ImageSource::Wallet), config.clone()).unwrap();
        let hyperliquid = Downloader::new(args_for(ImageSource::Hyperliquid), config).unwrap();

        assert!(jupiter.icon_fallback.is_some());
        assert!(wallet.icon_fallback.is_some());
        assert!(hyperliquid.icon_fallback.is_none());
    }

    #[tokio::test]
    async fn test_fallback_image_url_without_icon_fallback_skips() {
        let downloader = Downloader::new(args_for(ImageSource::Hyperliquid), ImgDownloaderConfig::load().unwrap()).unwrap();

        assert_eq!(downloader.fallback_image_url(&AssetImage::mock_with_token(Chain::Solana, "3bfv2scCdbvumVBc3Sar5QhYXx7Ecsi8EFF2akjxe329")).await, None);
    }

    #[test]
    fn test_supported_token_images_skips_deprecated_and_tokenless_chains() {
        let supported = AssetImage::mock_with_token(Chain::Base, "0x1");
        let images = Chain::deprecated()
            .into_iter()
            .chain([Chain::Cosmos, Chain::Osmosis, Chain::Injective])
            .map(|chain| AssetImage::mock_with_token(chain, "0x1"))
            .chain([supported.clone()])
            .collect();

        assert_eq!(Downloader::supported_token_images(images), vec![supported]);
    }

    #[test]
    fn test_pending_asset_image_uses_checksum_token_id() {
        let pending = Downloader::pending_asset_image(
            AssetImage {
                chain: Chain::Base,
                token_id: "0xdf1cf211d38e7762c9691be4d779a441a17a6cfc".to_string(),
                image_url: String::new(),
            },
            Path::new("/tmp/assets"),
        )
        .unwrap();

        assert_eq!(pending.image.token_id, "0xDF1Cf211D38E7762c9691Be4D779A441a17A6cFC");
        assert_eq!(pending.path, Path::new("/tmp/assets/base/assets/0xDF1Cf211D38E7762c9691Be4D779A441a17A6cFC/logo.png"));
    }

    #[test]
    fn test_pending_asset_image_maps_stellar_symbol_issuer_token_id() {
        let issuer = "GDM4RQUQQUVSKQA7S6EM7XBZP3FCGH4Q7CL6TABQ7B2BEJ5ERARM2M5M";

        let pending = Downloader::pending_asset_image(
            AssetImage {
                chain: Chain::Stellar,
                token_id: format!("VELO-{issuer}"),
                image_url: String::new(),
            },
            Path::new("/tmp/assets"),
        )
        .unwrap();
        assert_eq!(pending.path, Path::new(&format!("/tmp/assets/stellar/assets/{issuer}::VELO/logo.png")));

        let mapping = |token_id: &str| Downloader::provider_token_id(Chain::Stellar, token_id.to_string());
        assert_eq!(mapping("AQUA-GBNZILSTVQZ4R7IKQDGHYGY2QXL5QOFJYQMXPKWRRM5PAV7Y4M67AQUA"), "GBNZILSTVQZ4R7IKQDGHYGY2QXL5QOFJYQMXPKWRRM5PAV7Y4M67AQUA::AQUA");
        assert_eq!(mapping(&format!("usdc-{issuer}")), format!("{issuer}::USDC"));
        assert_eq!(mapping(&format!("{issuer}::VELO")), format!("{issuer}::VELO"));
        assert_eq!(mapping("CBIJBDNZNF4X35BJ4FFZWCDBSCKOP5NB4PLG4SNENRMLAPYG4P5FM6VN"), "CBIJBDNZNF4X35BJ4FFZWCDBSCKOP5NB4PLG4SNENRMLAPYG4P5FM6VN");
        assert_eq!(mapping("X-GHI"), "X-GHI");
    }

    #[tokio::test]
    #[ignore]
    async fn test_http_client_follows_redirects() {
        let client = Downloader::build_http_client(Duration::from_secs(15)).unwrap();
        let response = client.get("https://arweave.net/FsvU6_bOaju6cJEmmNTLzy7ZT7gN_YVIvLdTciHb47A").send().await.unwrap();
        assert!(response.status().is_success());
        assert!(!response.url().as_str().starts_with("https://arweave.net/"));
    }
}
