---
name: ghdrop
description: Upload a local file to get a public URL so it can be embedded in GitHub PRs, issues and comments. Use it whenever you need to show a screenshot, image, recording, log or artifact on GitHub. The GitHub API cannot upload attachments.
---

# ghdrop: share local files on GitHub

GitHub's API can't attach files. To embed an image in a PR or comment, the image has to be at a
public URL. `ghdrop` uploads a file to Cloudflare R2 and prints that URL. It renders without a
GitHub login.

## Use it for

- Screenshots, before/after images and recordings in PRs or issues, including PR evidence
- Logs, profiles or reports attached to a comment

Don't use it for anything secret. **Anyone with the URL can read the file.** Never upload credentials,
`.env` files, keys, tokens or private customer data. Check screenshots for secrets before uploading.

## Usage

```sh
ghdrop upload shot.png              # one URL per line, in argument order
ghdrop upload -m before.png after.png   # ![name](url) for images, [name](url) otherwise
ghdrop upload --json a.log          # [{"url","key","name","size","contentType"}]
ghdrop upload -n fixed.png shot.png # override the stored name (single file)
ghdrop delete <url>
```

Comment on a PR:

```sh
URL=$(ghdrop upload ./shot.png)
gh pr comment 123 --body "Fixed the overflow:

![shot]($URL)"
```

Append to a PR body:

```sh
MD=$(ghdrop upload -m before.png after.png)
gh pr edit 123 --body "$(gh pr view 123 --json body -q .body)

## Evidence

$MD"
```

Images and videos are shrunk automatically. URLs never change, so upload again for a new version. The limit is 100 MB per file.

## If it fails: STOP

If `ghdrop` is missing, reports that it isn't configured, or fails with HTTP 403 or a network error,
**stop and tell the user** what failed. Setting it up needs credentials from the user.

Never work around it. Don't commit images to the repo, don't link `raw.githubusercontent.com` or
`/blob/` URLs (they return 404 on private repos), don't use another file host, and don't try to
create Cloudflare credentials yourself.
