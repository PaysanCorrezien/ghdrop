# ghdrop

Upload a file to Cloudflare R2 and print a public URL that can't be guessed. Use it to embed
screenshots and logs in GitHub PRs, issues and comments from a terminal.
It's a single small binary that talks straight to R2's S3 API, so there's no Worker or server to run.

```sh
ghdrop upload shot.png                 # https://drop.example.com/3f9c…e1/shot.png
ghdrop upload -m before.png after.png  # ![before.png](…) Markdown, one per line
ghdrop upload --json report.html       # [{"url","key","name","size","contentType"}]
ghdrop upload -n fixed.png shot.png    # store under another filename
ghdrop delete https://drop.example.com/3f9c…e1/shot.png
```

Keys look like `<128-bit random hex>/<filename>`. Images and videos get their real content type, so
they render inline on GitHub. Objects are cached as immutable. The size limit is 100 MB.
**Anyone with the URL can read the file.**

Files are optimized automatically; there are no flags for it. PNGs are recompressed losslessly. Videos are
re-encoded to a web-friendly H.264 MP4 (at most 1080p wide) when `ffmpeg` is on `PATH`; the Nix package
bundles it. The original is kept whenever the optimized file isn't smaller.

## Install

- Binaries: [releases](../../releases) (`ghdrop-{linux,darwin}-{x64,arm64}`, `ghdrop-win-x64.exe`).
- Cargo: `cargo install --git https://github.com/PaysanCorrezien/ghdrop`
- Nix: `nix run github:PaysanCorrezien/ghdrop -- --help`, or add the flake as an input and use
  `inputs.ghdrop.packages.${system}.default` (or `overlays.default`).

## Cloudflare setup (once)

1. In R2, create a bucket (for example `drop`).
2. In the bucket's **Settings → Custom Domains**, connect a subdomain such as `drop.example.com`.
   Leave the `r2.dev` URL disabled. Custom domains never list the bucket's contents.
3. Under **R2 → Manage API tokens**, create a token with **Object Read & Write** limited to that
   bucket. One token can be shared by all your machines; keep it in your password manager.
4. On each machine, run this once (afterwards ghdrop needs nothing else):

```sh
ghdrop login https://drop.example.com \
  --endpoint https://<account-id>.r2.cloudflarestorage.com --bucket drop \
  --access-key <id> --secret-key <secret>
```

`ghdrop login` writes `config.json` with mode 0600 to the platform config directory:
`~/.config/ghdrop` on Linux, `~/Library/Application Support/ghdrop` on macOS and `%APPDATA%\ghdrop` on Windows.

Settings are resolved in this order: flags (`--url --endpoint --bucket --access-key --secret-key`), then
environment variables (`GHDROP_URL GHDROP_ENDPOINT GHDROP_BUCKET GHDROP_ACCESS_KEY_ID GHDROP_SECRET_ACCESS_KEY`,
each also accepted as `*_FILE` pointing at a file that holds the value, which works well with agenix or sops),
then the config file.

## Expiring old files

Uploads are kept until you delete them. To delete them automatically after some time, open the bucket's
**Settings → Object lifecycle rules**, add a rule for every prefix and choose
"Delete objects N days after upload". You can also run:
`wrangler r2 bucket lifecycle add drop expire-all --expire-days 30`

## Agents

[`skills/ghdrop/SKILL.md`](skills/ghdrop/SKILL.md) teaches coding agents such as Claude Code and Codex to use ghdrop.

## References

Inspired by [juliusmarminge/gh-file-drop](https://github.com/juliusmarminge/gh-file-drop): the CLI
interface and agent skill follow its design. This version drops the Worker and signs requests to R2 directly.
Also see how [pingdotgg/t3code](https://github.com/pingdotgg/t3code) PRs embed images.

## License

MIT
