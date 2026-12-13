use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{env, fs, path::PathBuf, process::exit};

const MAX: u64 = 100 * 1024 * 1024;
const HELP: &str = "ghdrop - upload files to Cloudflare R2 and print public URLs

Usage:
  ghdrop upload [-m|--markdown] [--json] [-n NAME] <files...>
  ghdrop delete <url>
  ghdrop login <public-url> --endpoint URL --bucket NAME --access-key ID --secret-key KEY

Global flags: --url --endpoint --bucket --access-key --secret-key
Env: GHDROP_URL GHDROP_ENDPOINT GHDROP_BUCKET GHDROP_ACCESS_KEY_ID GHDROP_SECRET_ACCESS_KEY
     (each also as *_FILE pointing at a file holding the value)
Config: <config dir>/ghdrop/config.json (written by `ghdrop login`)";

struct Cfg {
    url: String,
    endpoint: String,
    bucket: String,
    access: String,
    secret: String,
}

fn die(msg: impl std::fmt::Display) -> ! {
    eprintln!("error: {msg}");
    exit(1)
}

fn config_path() -> PathBuf {
    let base = if cfg!(windows) {
        env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    base.unwrap_or_else(|| die("cannot find config directory"))
        .join("ghdrop/config.json")
}

fn resolve(flags: &[(String, String)]) -> Cfg {
    let file: Value = fs::read_to_string(config_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(Value::Null);
    let get = |flag: &str, var: &str, key: &str| -> String {
        if let Some((_, v)) = flags.iter().find(|(k, _)| k == flag) {
            return v.clone();
        }
        if let Ok(v) = env::var(var) {
            return v;
        }
        if let Ok(p) = env::var(format!("{var}_FILE")) {
            return fs::read_to_string(&p)
                .unwrap_or_else(|e| die(format!("{var}_FILE {p}: {e}")))
                .trim()
                .to_string();
        }
        file[key].as_str().map(str::to_string).unwrap_or_else(|| {
            die(format!(
                "ghdrop is not configured: missing {key} (pass --{flag}, set {var}, or run `ghdrop login`)"
            ))
        })
    };
    Cfg {
        url: get("url", "GHDROP_URL", "url").trim_end_matches('/').into(),
        endpoint: get("endpoint", "GHDROP_ENDPOINT", "endpoint")
            .trim_end_matches('/')
            .into(),
        bucket: get("bucket", "GHDROP_BUCKET", "bucket"),
        access: get("access-key", "GHDROP_ACCESS_KEY_ID", "accessKeyId"),
        secret: get("secret-key", "GHDROP_SECRET_ACCESS_KEY", "secretAccessKey"),
    }
}

pub fn content_type(name: &str) -> &'static str {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "txt" | "log" => "text/plain; charset=utf-8",
        "json" => "application/json",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

pub fn sanitize(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect();
    let s = s.trim_start_matches('.');
    if s.is_empty() {
        "file".into()
    } else {
        s.into()
    }
}

fn is_video(name: &str) -> bool {
    content_type(name).starts_with("video/")
}

/// Shrinks PNGs losslessly and re-encodes videos to web MP4 (when ffmpeg is on PATH).
/// The original is kept whenever the result is not smaller.
fn optimize(path: &str, name: String) -> (String, Vec<u8>) {
    let read = || fs::read(path).unwrap_or_else(|e| die(format!("{path}: {e}")));
    if content_type(&name) == "image/png" {
        let body = read();
        let mut o = oxipng::Options::from_preset(2);
        o.strip = oxipng::StripChunks::Safe;
        return match oxipng::optimize_from_memory(&body, &o) {
            Ok(small) if small.len() < body.len() => (name, small),
            _ => (name, body),
        };
    }
    if is_video(&name) {
        let mut id = [0u8; 8];
        let _ = getrandom::fill(&mut id);
        let tmp = env::temp_dir().join(format!("ghdrop-{}.mp4", hex(&id)));
        let ok = std::process::Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-y",
                "-v",
                "error",
                "-i",
                path,
                "-map",
                "0:v:0",
                "-map",
                "0:a:0?",
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-crf",
                "28",
                "-pix_fmt",
                "yuv420p",
                "-vf",
                "scale='min(1920,iw)':-2",
                "-c:a",
                "aac",
                "-b:a",
                "96k",
                "-movflags",
                "+faststart",
            ])
            .arg(&tmp)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        let small = if ok { fs::read(&tmp).ok() } else { None };
        let _ = fs::remove_file(&tmp);
        let orig_len = fs::metadata(path).map(|m| m.len()).unwrap_or(u64::MAX);
        if let Some(small) = small.filter(|b| (b.len() as u64) < orig_len) {
            let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(&name);
            return (format!("{stem}.mp4"), small);
        }
    } else if fs::metadata(path).map(|m| m.len() > MAX).unwrap_or(false) {
        die(format!("{path}: file too large (max 100 MB)"))
    }
    (name, read())
}

/// Accepts a URL, Markdown link or bare `<32 hex>/<name>` key and returns the key.
pub fn parse_key(target: &str, base: &str) -> Option<String> {
    let t = target.trim();
    let t = t.rsplit_once("](").map(|(_, u)| u).unwrap_or(t);
    let t = t
        .trim_end_matches(')')
        .trim_matches(|c| c == '<' || c == '>');
    let t = t
        .strip_prefix(&format!("{}/", base.trim_end_matches('/')))
        .unwrap_or(t);
    let t = t
        .split(['?', '#'])
        .next()
        .unwrap_or(t)
        .trim_start_matches('/');
    let (id, name) = t.split_once('/')?;
    let ok = id.len() == 32
        && id.bytes().all(|b| b.is_ascii_hexdigit())
        && !name.is_empty()
        && sanitize(name) == name;
    ok.then(|| t.to_string())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn hmac(key: &[u8], msg: &str) -> Vec<u8> {
    let mut m = Hmac::<Sha256>::new_from_slice(key).unwrap();
    m.update(msg.as_bytes());
    m.finalize().into_bytes().to_vec()
}

pub fn amz_date(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    format!(
        "{y:04}{m:02}{d:02}T{:02}{:02}{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[allow(clippy::too_many_arguments)]
/// SigV4 Authorization header for an S3 request (region "auto", path-style).
pub fn sign(
    method: &str,
    host: &str,
    path: &str,
    headers: &[(&str, String)],
    payload_hash: &str,
    date: &str,
    access: &str,
    secret: &str,
) -> String {
    let mut h: Vec<(String, String)> = headers
        .iter()
        .map(|(k, v)| (k.to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    h.push(("host".into(), host.into()));
    h.sort();
    let canon_headers: String = h.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();
    let signed: Vec<&str> = h.iter().map(|(k, _)| k.as_str()).collect();
    let signed = signed.join(";");
    let req = format!("{method}\n{path}\n\n{canon_headers}\n{signed}\n{payload_hash}");
    let scope = format!("{}/auto/s3/aws4_request", &date[..8]);
    let sts = format!(
        "AWS4-HMAC-SHA256\n{date}\n{scope}\n{}",
        hex(&Sha256::digest(req))
    );
    let mut k = hmac(format!("AWS4{secret}").as_bytes(), &date[..8]);
    for part in ["auto", "s3", "aws4_request"] {
        k = hmac(&k, part);
    }
    format!(
        "AWS4-HMAC-SHA256 Credential={access}/{scope}, SignedHeaders={signed}, Signature={}",
        hex(&hmac(&k, &sts))
    )
}

fn s3(cfg: &Cfg, method: &str, key: &str, body: &[u8], extra: &[(&str, String)]) {
    let host = cfg.endpoint.split("://").nth(1).unwrap_or(&cfg.endpoint);
    let path = format!("/{}/{}", cfg.bucket, key);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    let date = amz_date(now.as_secs());
    let hash = hex(&Sha256::digest(body));
    let mut headers: Vec<(&str, String)> = extra.to_vec();
    headers.push(("x-amz-content-sha256", hash.clone()));
    headers.push(("x-amz-date", date.clone()));
    let auth = sign(
        method,
        host,
        &path,
        &headers,
        &hash,
        &date,
        &cfg.access,
        &cfg.secret,
    );
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .into();
    let url = format!("{}{}", cfg.endpoint, path);
    let mut req = ureq::http::Request::builder().method(method).uri(url);
    for (k, v) in &headers {
        req = req.header(*k, v);
    }
    let req = req
        .header("authorization", auth)
        .body(body.to_vec())
        .unwrap_or_else(|e| die(e));
    let mut res = agent
        .run(req)
        .unwrap_or_else(|e| die(format!("request failed: {e}")));
    let code = res.status().as_u16();
    if !(200..300).contains(&code) {
        let text = res.body_mut().read_to_string().unwrap_or_default();
        die(format!("HTTP {code} from R2: {}", text.trim()))
    }
}

fn main() {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let args: Vec<String> = env::args().skip(1).collect();
    let mut flags = Vec::new();
    let mut pos = Vec::new();
    let (mut md, mut js) = (false, false);
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-h" | "--help" | "help" => {
                println!("{HELP}");
                return;
            }
            "-V" | "--version" => {
                println!("ghdrop {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "-m" | "--markdown" => md = true,
            "--json" => js = true,
            "-n" | "--name" | "--url" | "--endpoint" | "--bucket" | "--access-key"
            | "--secret-key" => {
                let v = it
                    .next()
                    .unwrap_or_else(|| die(format!("{a} needs a value")));
                let k = if a == "-n" {
                    "name"
                } else {
                    a.trim_start_matches('-')
                };
                flags.push((k.to_string(), v));
            }
            s if s.starts_with('-') && s.len() > 1 => die(format!("unknown flag {s}")),
            _ => pos.push(a),
        }
    }
    let flag = |k: &str| flags.iter().find(|(f, _)| f == k).map(|(_, v)| v.clone());
    match pos.first().map(String::as_str) {
        Some("upload") => {
            let files = &pos[1..];
            if files.is_empty() {
                die("upload needs at least one file")
            }
            let name = flag("name");
            if name.is_some() && files.len() > 1 {
                die("-n works with a single file only")
            }
            let cfg = resolve(&flags);
            let mut out = Vec::new();
            for f in files {
                let base = std::path::Path::new(f)
                    .file_name()
                    .unwrap()
                    .to_string_lossy();
                let (name, body) = optimize(f, sanitize(name.as_deref().unwrap_or(&base)));
                if body.len() as u64 > MAX {
                    die(format!("{f}: file too large (max 100 MB)"))
                }
                let mut id = [0u8; 16];
                getrandom::fill(&mut id).unwrap_or_else(|e| die(e));
                let key = format!("{}/{}", hex(&id), name);
                let ct = content_type(&name);
                s3(
                    &cfg,
                    "PUT",
                    &key,
                    &body,
                    &[
                        ("content-type", ct.into()),
                        (
                            "cache-control",
                            "public, max-age=31536000, immutable".into(),
                        ),
                    ],
                );
                let url = format!("{}/{}", cfg.url, key);
                out.push(json!({"url": url, "key": key, "name": name, "size": body.len(), "contentType": ct}));
            }
            for o in &out {
                let (u, n) = (o["url"].as_str().unwrap(), o["name"].as_str().unwrap());
                if js {
                } else if md && o["contentType"].as_str().unwrap().starts_with("image/") {
                    println!("![{n}]({u})")
                } else if md {
                    println!("[{n}]({u})")
                } else {
                    println!("{u}")
                }
            }
            if js {
                println!("{}", serde_json::to_string_pretty(&out).unwrap())
            }
        }
        Some("delete") => {
            let target = pos.get(1).unwrap_or_else(|| die("delete needs a URL"));
            let cfg = resolve(&flags);
            let key = parse_key(target, &cfg.url)
                .unwrap_or_else(|| die(format!("not a ghdrop URL or key: {target}")));
            let key = key.as_str();
            s3(&cfg, "DELETE", key, b"", &[]);
            println!("deleted {key}");
        }
        Some("login") => {
            let url = pos
                .get(1)
                .unwrap_or_else(|| die("login needs the public URL"));
            let need = |k: &str| flag(k).unwrap_or_else(|| die(format!("login needs --{k}")));
            let v = json!({
                "url": url.trim_end_matches('/'),
                "endpoint": need("endpoint"),
                "bucket": need("bucket"),
                "accessKeyId": need("access-key"),
                "secretAccessKey": need("secret-key"),
            });
            let p = config_path();
            fs::create_dir_all(p.parent().unwrap()).unwrap_or_else(|e| die(e));
            let mut o = fs::OpenOptions::new();
            o.write(true).create(true).truncate(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
            let mut f = o
                .open(&p)
                .unwrap_or_else(|e| die(format!("{}: {e}", p.display())));
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                f.set_permissions(fs::Permissions::from_mode(0o600))
                    .unwrap_or_else(|e| die(e));
            }
            std::io::Write::write_all(&mut f, serde_json::to_string_pretty(&v).unwrap().as_bytes())
                .unwrap_or_else(|e| die(e));
            println!("saved {}", p.display());
        }
        _ => {
            eprintln!("{HELP}");
            exit(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types() {
        assert_eq!(content_type("a.PNG"), "image/png");
        assert_eq!(content_type("a.jpeg"), "image/jpeg");
        assert_eq!(content_type("a.svg"), "image/svg+xml");
        assert_eq!(content_type("a.mov"), "video/quicktime");
        assert_eq!(content_type("a.webm"), "video/webm");
        assert_eq!(content_type("noext"), "application/octet-stream");
    }

    #[test]
    fn names() {
        assert_eq!(sanitize("my shot (1).png"), "my-shot--1-.png");
        assert_eq!(sanitize("../x.png"), "-x.png");
        assert_eq!(sanitize(".."), "file");
    }

    #[test]
    fn keys() {
        let b = "https://d.example";
        let k = "0123456789abcdef0123456789abcdef/a.png";
        assert_eq!(parse_key(&format!("{b}/{k}"), b).as_deref(), Some(k));
        assert_eq!(parse_key(&format!("{b}/{k})"), b).as_deref(), Some(k));
        assert_eq!(
            parse_key(&format!("![a.png]({b}/{k})"), b).as_deref(),
            Some(k)
        );
        assert_eq!(parse_key(&format!("{b}/{k}?x=1"), b).as_deref(), Some(k));
        assert_eq!(parse_key(k, b).as_deref(), Some(k));
        assert_eq!(parse_key("https://other/x/y.png", b), None);
        assert_eq!(parse_key("abc/a.png", b), None);
        assert_eq!(
            parse_key(&format!("{b}/0123456789abcdef0123456789abcdef/a b.png"), b),
            None
        );
    }

    #[test]
    fn dates() {
        assert_eq!(amz_date(0), "19700101T000000Z");
        assert_eq!(amz_date(1369353600), "20130524T000000Z");
        assert_eq!(amz_date(1709251199), "20240229T235959Z");
    }

    #[test]
    fn aws_get_object_example() {
        let e = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        let auth = sign(
            "GET",
            "examplebucket.s3.amazonaws.com",
            "/test.txt",
            &[
                ("range", "bytes=0-9".into()),
                ("x-amz-content-sha256", e.into()),
                ("x-amz-date", "20130524T000000Z".into()),
            ],
            e,
            "20130524T000000Z",
            "AKIAIOSFODNN7EXAMPLE",
            "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
        );
        assert!(auth.starts_with("AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/auto/s3/aws4_request, SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, Signature="));
    }
}
