# Assets CLI

Run from `cli/`; images are written to `../blockchains` unless `--folder` is given. Providers: `coingecko`, `coinmarketcap`, `jupiter`, `dexscreener`, `hyperliquid`, and `wallet`.

All providers implement `ImageProvider` for ID lookups and `ImageListProvider` for top and trending lists. The downloader selects the requested operation before starting a download.

Check existing token images and print invalid paths:

```sh
cargo run -- check ../blockchains/ethereum/assets/0x.../logo.png
```

The command exits unsuccessfully when a path is unreadable, is not PNG or WEBP content, cannot be decoded, or is not square.

## Provider contract

- `ImageProvider::get_asset_images(id)` uses the selected provider's identifier and returns zero or more token images. A successful response with no usable matching logo returns an empty list; request failures propagate as errors.
- `ImageListProvider: ImageProvider` adds top and trending selections. Implement it only when both selections have an intentional data source; do not add unsupported-method stubs.
- An explicit ID takes precedence over list mode. Without an ID, provider selection requires list support before creating output files.
- Providers fetch metadata and map it to `AssetImage`. The downloader owns address formatting, output paths, existing-image checks, image conversion, and compression.
- The downloader skips tokens on chains the wallet has deprecated or has no token support for (`Chain::is_deprecated`, `Chain::default_asset_type`), whichever provider lists them.
- Top and trending are provider-specific selections, not a common ranking algorithm. Paid boosts must be identified explicitly if added as a source.

| Provider | ID | Top source | Trending source |
| --- | --- | --- | --- |
| CoinGecko | Coin ID | Markets ordered by market cap | Search trending |
| CoinMarketCap | Coin ID or symbol | Latest listings | Latest trending |
| Jupiter | Token mint | Verified-token list, limited by count | Top trending for the configured interval, filtered to verified tokens |
| DexScreener | Gem asset ID (`chain_token-address`) | Tokens from trending metas ranked by 24-hour volume | Tokens from trending metas ranked by 24-hour volume |
| Hyperliquid | Perpetual market name (`COMP`, `xyz:TSLA`) | Listed perpetuals ranked by 24-hour volume, then every traded spot token | Most recently listed perpetuals of each dex, then newest spot listings |
| Wallet | Gem asset ID (`chain_token-id`) | Assets under the API's `gainers` tag | Assets under the API's `trending` tag |

## DexScreener

Fetch a missing token logo by Gem asset ID (`<chain>_<token-address>`):

```sh
cargo run -- --source dexscreener \
  --id robinhood_0x15d36b6a28d8327abc7afabf0f106ae2c9af5c4d
```

Uses the public [token-pairs API](https://docs.dexscreener.com/api/reference) without an API key. Use Gem chain names, such as `smartchain` for BSC and `avalanchec` for Avalanche C-Chain.

List modes fetch `/metas/trending/v1`, then `/metas/meta/v1/{slug}` for each distinct meta. Both modes use that candidate set; they do not represent a global token ranking. Requests are spaced one second apart.

Configuration in `config.yml`:

```yaml
dexscreener:
  top:
    count: 50
  trending:
    count: 50
```

Top and trending both rank tokens by 24-hour volume, with separate counts. There are no minimum market cap, liquidity, or volume filters. The pool with the most known liquidity supplies each token's volume and image; pools without liquidity data remain eligible. Duplicate meta entries do not multiply activity. Liquidity, then chain/address, break ranking ties. Tokens without daily volume or a usable image are excluded. The count is applied after deduplication. Explicit ID lookups do not use this ranking.

Keep these controls in `config.yml`.

Only a matching chain and base-token address can supply the logo. Missing logo metadata or unmatched tokens return no images, consistent with the other providers. Existing logos are preserved. Images use the shared PNG conversion, 256×256 resizing, compression, and address formatting pipeline.

In CI, select `dexscreener` in **[Get Assets] By Provider**. Leave ID empty and select `top` or `trending` for lists, or supply one asset ID or comma-separated IDs for explicit lookups.

## Hyperliquid

Writes perpetual logos to `hypercore/assets/perpetual::<market>/logo.png` and spot token logos to `hypercore/assets/<SYMBOL>::<token-id>::<index>/logo.png`. List modes read the markets the wallet lists through wallet Core's HyperCore client, on the main dex and on `xyz`, the one HIP-3 dex it loads (markets named `xyz:<coin>`): markets with 24-hour volume, skipping those named after a chain's native coin (such as `BTC` or `HYPE`), which the wallet draws with its bundled chain icon. List modes then append the spot tokens the wallet lists, every token traded in the spot universe once — a spot token named after a chain's coin (native `HYPE`) is its own asset and needs its own logo. Logos come from Hyperliquid's own coin icons, `https://app.hyperliquid.xyz/coins/<name>.svg`; a coin without an icon gets an HTML page there and is skipped.

```sh
cargo run -- --source hyperliquid --mode top
cargo run -- --source hyperliquid --id COMP
cargo run -- --source hyperliquid --id xyz:TSLA
```

Configuration in `config.yml`:

```yaml
hyperliquid:
  url: "https://api.hyperliquid.xyz"
  top:
    count: 500
  trending:
    count: 10
```

`top` covers every listed market while `count` exceeds their number. `trending` takes `count` newest listings from each dex, since Hyperliquid appends markets to each dex's universe.

## Wallet

Fetches logos for the tokens the wallet surfaces but the repo lacks, closing the gap between what the app's `trending` and `gainers` tags show and what the other fetchers pick up from provider rankings.

```sh
cargo run -- --source wallet --mode top       # gainers tag
cargo run -- --source wallet --mode trending  # trending tag
cargo run -- --source wallet --id ethereum_0x1f9840a85d5aF5bf1D1762F925BDADdC4201F984
```

List modes read the public wallet API (`/v1/assets/search?tags=...`, `api.gemwallet.com`, no key) and skip assets whose `hasImage` flag is already set. Each missing token resolves through CoinGecko's public endpoints without a key: first `coins/<platform>/contract/<address>`, then a symbol search whose candidates are kept only when their platform contract matches the token exactly, so a colliding symbol can never supply a wrong logo. Solana tokens resolve through Jupiter's verified-token icons instead. Chains without a CoinGecko platform are skipped with a logged reason.

Configuration in `config.yml`:

```yaml
wallet:
  url: "https://api.gemwallet.com"
```
