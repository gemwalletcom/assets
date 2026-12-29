# Gem Wallet Assets

Logos for the blockchains, tokens, perpetuals and staking validators shown in [Gem Wallet](https://gemwallet.com).

```
blockchains/<network>/logo.png                        blockchain logo
blockchains/<network>/assets/<token>/logo.png         token logo
blockchains/<network>/validators/<address>/logo.png   validator logo
lists/                                                curated collection images
```

## Add a logo

1. Add `blockchains/<network>/assets/<token>/logo.png`. Use the checksum (EIP-55) address on EVM chains, and the token's own identifier elsewhere.
2. Use a square PNG or WEBP, 256×256 if you can, compressed.
3. Leave `assets.json` alone: it is generated.
4. Open a pull request.

The full image rules are in [AGENTS.md](./AGENTS.md), and the downloader and checker are described in [cli/README.md](./cli/README.md).

## License

[MIT](./LICENSE)
