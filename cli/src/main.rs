mod cli_args;
mod config;
mod downloader;
mod error;
mod image;
mod providers;
#[cfg(test)]
mod testkit;

use crate::config::ImgDownloaderConfig;
use cli_args::Command;
use downloader::Downloader;
use std::error::Error;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let args = match cli_args::Args::parse() {
        Ok(args) => args,
        Err(usage) => {
            eprintln!("{usage}");
            std::process::exit(2);
        }
    };
    let img_config = ImgDownloaderConfig::load()?;
    if let Some(Command::Check { images }) = &args.command {
        let invalid_images = image::invalid_image_paths(images, &img_config.image.asset_types);
        for image in &invalid_images {
            println!("{}", image.display());
        }
        if invalid_images.is_empty() {
            return Ok(());
        }
        return Err(format!("{} invalid images", invalid_images.len()).into());
    }

    Downloader::new(args, img_config)?.start().await
}
