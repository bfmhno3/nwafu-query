//! `nwq sync`: download the prebuilt index, verify it and replace the local copy atomically.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, bail};
use indicatif::{ProgressBar, ProgressStyle};
use reqwest::Url;
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

pub const DEFAULT_INDEX_URL: &str =
    "https://github.com/bfmhno3/nwafu-query/releases/download/index/";

/// Describes the **uncompressed** `index.sqlite`.
#[derive(Debug, serde::Deserialize)]
pub struct Manifest {
    pub schema_version: u32,
    pub built_at: String,
    pub sha256: String,
    pub size: u64,
}

/// manifest.json and index.sqlite.zst URLs under `base` (a trailing `/` is added if missing).
fn endpoints(base: &str) -> anyhow::Result<(Url, Url)> {
    let mut url = Url::parse(base).with_context(|| format!("索引地址无效：{base}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        bail!("索引地址必须是 http(s)：{base}");
    }
    if !url.path().ends_with('/') {
        let path = format!("{}/", url.path());
        url.set_path(&path);
    }
    Ok((url.join("manifest.json")?, url.join("index.sqlite.zst")?))
}

fn check_schema(m: &Manifest) -> anyhow::Result<()> {
    let ours = nwq_store::SCHEMA_VERSION;
    if m.schema_version > ours {
        bail!(
            "远端索引 schema 版本 {} 高于本程序支持的 {ours}，请升级 nwq",
            m.schema_version
        );
    }
    if m.schema_version < ours {
        bail!(
            "远端索引 schema 版本 {} 低于本程序支持的 {ours}，请等待索引更新",
            m.schema_version
        );
    }
    if m.sha256.len() != 64
        || !m
            .sha256
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        bail!("索引清单无效：sha256 格式错误");
    }
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(s, "{b:02x}");
    }
    s
}

fn file_sha256(path: &Path) -> std::io::Result<String> {
    let mut f = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

/// Decompresses `zst` next to `dest`, verifies size and sha256, then atomically replaces `dest`.
fn install(zst: &Path, m: &Manifest, dest: &Path) -> anyhow::Result<()> {
    let dir = match dest.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let mut tmp = NamedTempFile::new_in(dir).context("创建临时文件失败")?;
    let mut decoder = zstd::stream::read::Decoder::new(File::open(zst)?).context("解压索引失败")?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = decoder.read(&mut buf).context("解压索引失败")?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > m.size {
            bail!("解压后的索引超过清单记录的 {} 字节", m.size);
        }
        hasher.update(&buf[..n]);
        tmp.write_all(&buf[..n])?;
    }
    if total != m.size {
        bail!("索引大小不符：期望 {} 字节，实际 {total} 字节", m.size);
    }
    let actual = hex(&hasher.finalize());
    if actual != m.sha256 {
        bail!(
            "索引校验失败：sha256 不符（期望 {}，实际 {actual}）",
            m.sha256
        );
    }
    tmp.as_file().sync_all()?;
    tmp.persist(dest)
        .with_context(|| format!("替换索引 {} 失败", dest.display()))?;
    Ok(())
}

pub fn run(db: &Path, base: &str, force: bool) -> anyhow::Result<ExitCode> {
    let (manifest_url, zst_url) = endpoints(base)?;
    let client = reqwest::Client::builder()
        .user_agent(nwq_crawl::fetch::USER_AGENT)
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(60))
        .build()?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;

    let manifest_text = runtime
        .block_on(async {
            client
                .get(manifest_url.clone())
                .send()
                .await?
                .error_for_status()?
                .text()
                .await
        })
        .with_context(|| format!("获取索引清单失败：{manifest_url}"))?;
    let m: Manifest = serde_json::from_str(&manifest_text).context("索引清单格式无效")?;
    check_schema(&m)?;

    if !force
        && fs::metadata(db).is_ok_and(|md| md.len() == m.size)
        && file_sha256(db).is_ok_and(|h| h == m.sha256)
    {
        println!("已是最新（构建于 {}）", m.built_at);
        return Ok(ExitCode::SUCCESS);
    }

    let dir = match db.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    fs::create_dir_all(dir).with_context(|| format!("创建目录 {} 失败", dir.display()))?;

    let mut download = NamedTempFile::new_in(dir).context("创建临时文件失败")?;
    runtime
        .block_on(async {
            let mut resp = client
                .get(zst_url.clone())
                .send()
                .await?
                .error_for_status()?;
            let pb = match resp.content_length() {
                Some(len) => {
                    let pb = ProgressBar::new(len);
                    pb.set_style(
                        ProgressStyle::with_template(
                            "{msg} [{bar:30}] {bytes}/{total_bytes} {bytes_per_sec} 剩余 {eta}",
                        )?
                        .progress_chars("=> "),
                    );
                    pb
                }
                None => {
                    let pb = ProgressBar::new_spinner();
                    pb.set_style(ProgressStyle::with_template(
                        "{msg} {spinner} {bytes} {bytes_per_sec}",
                    )?);
                    pb
                }
            };
            pb.set_message("下载索引");
            while let Some(chunk) = resp.chunk().await? {
                download.write_all(&chunk)?;
                pb.inc(chunk.len() as u64);
            }
            pb.finish_and_clear();
            anyhow::Ok(())
        })
        .with_context(|| format!("下载索引失败：{zst_url}"))?;
    download.flush()?;

    eprintln!("正在解压并校验…");
    install(download.path(), &m, db)?;
    println!(
        "已更新索引：{}（构建于 {}，{}）",
        db.display(),
        m.built_at,
        crate::human_size(m.size)
    );
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha(b: &[u8]) -> String {
        hex(&Sha256::digest(b))
    }

    fn manifest(payload: &[u8]) -> Manifest {
        Manifest {
            schema_version: nwq_store::SCHEMA_VERSION,
            built_at: "t".into(),
            sha256: sha(payload),
            size: payload.len() as u64,
        }
    }

    fn setup(payload: &[u8]) -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("index.sqlite");
        fs::write(&dest, b"old").unwrap();
        let zst = dir.path().join("index.sqlite.zst");
        fs::write(&zst, zstd::encode_all(payload, 3).unwrap()).unwrap();
        (dir, dest, zst)
    }

    fn file_count(dir: &Path) -> usize {
        fs::read_dir(dir).unwrap().count()
    }

    #[test]
    fn install_replaces_dest_when_hash_matches() {
        let payload = b"new index";
        let (dir, dest, zst) = setup(payload);
        install(&zst, &manifest(payload), &dest).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), payload);
        assert_eq!(file_count(dir.path()), 2);
    }

    #[test]
    fn install_rejects_hash_mismatch() {
        let payload = b"new index";
        let (dir, dest, zst) = setup(payload);
        let mut m = manifest(payload);
        m.sha256 = sha(b"other");
        let e = install(&zst, &m, &dest).unwrap_err().to_string();
        assert!(e.contains("校验失败"), "{e}");
        assert_eq!(fs::read(&dest).unwrap(), b"old");
        assert_eq!(file_count(dir.path()), 2);
    }

    #[test]
    fn install_rejects_oversize() {
        let payload = b"new index";
        let (dir, dest, zst) = setup(payload);
        let mut m = manifest(payload);
        m.size -= 1;
        assert!(install(&zst, &m, &dest).is_err());
        assert_eq!(fs::read(&dest).unwrap(), b"old");
        assert_eq!(file_count(dir.path()), 2);
    }

    #[test]
    fn schema_mismatch_both_directions() {
        let mut m = manifest(b"x");
        assert!(check_schema(&m).is_ok());
        m.schema_version = nwq_store::SCHEMA_VERSION + 1;
        assert!(
            check_schema(&m)
                .unwrap_err()
                .to_string()
                .contains("升级 nwq")
        );
        m.schema_version = nwq_store::SCHEMA_VERSION - 1;
        assert!(
            check_schema(&m)
                .unwrap_err()
                .to_string()
                .contains("等待索引更新")
        );
    }

    #[test]
    fn endpoints_add_trailing_slash() {
        let (m, z) = endpoints("https://x/a").unwrap();
        assert_eq!(m.as_str(), "https://x/a/manifest.json");
        assert_eq!(z.as_str(), "https://x/a/index.sqlite.zst");
        assert!(endpoints("ftp://x/").is_err());
    }
}
