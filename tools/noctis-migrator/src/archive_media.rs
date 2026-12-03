use std::{
    collections::BTreeMap,
    env::{self, VarError},
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use sqlx::{MySqlConnection, PgConnection, Row};

use crate::{BATCH_SIZE, Mode, datasets::Dataset};

const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_MANIFEST_BYTES: u64 = 8 * 1024 * 1024;

struct Entry {
    size: u64,
    digest: [u8; 32],
}

pub(crate) struct MediaInput {
    root: PathBuf,
    digest: [u8; 32],
    entries: BTreeMap<String, Entry>,
}

impl MediaInput {
    pub(crate) fn from_env() -> Result<Option<Self>> {
        let root = env::var_os("NOCTIS_ARCHIVE_MEDIA_ROOT");
        let manifest = env::var("NOCTIS_ARCHIVE_MEDIA_MANIFEST");
        match (root, manifest) {
            (None, Err(VarError::NotPresent)) => Ok(None),
            (Some(root), Ok(manifest)) => {
                Self::open(Path::new(&root), Path::new(&manifest)).map(Some)
            }
            _ => bail!("set both archive media root and manifest"),
        }
    }

    fn open(root: &Path, manifest: &Path) -> Result<Self> {
        let root = root
            .canonicalize()
            .map_err(|_| anyhow::anyhow!("could not resolve archive media root"))?;
        ensure!(root.is_dir(), "archive media root is not a directory");
        let bytes = read_bounded(manifest, MAX_MANIFEST_BYTES)?;
        let entries = std::str::from_utf8(&bytes).context("archive manifest must be UTF-8")?;
        let mut by_key = BTreeMap::new();
        for line in entries.lines() {
            let mut fields = line.split('\t');
            let (Some(digest), Some(size), Some(key), None) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                bail!("invalid archive manifest record");
            };
            let id = key.strip_prefix("./attachments/").unwrap_or_default();
            ensure!(
                id.parse::<u64>()
                    .is_ok_and(|value| value > 0 && value.to_string() == id),
                "invalid archive manifest key"
            );
            let size: u64 = size
                .parse()
                .map_err(|_| anyhow::anyhow!("invalid archive manifest length"))?;
            ensure!(
                digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()),
                "invalid archive manifest digest"
            );
            let mut decoded = [0; 32];
            for (index, byte) in decoded.iter_mut().enumerate() {
                *byte = u8::from_str_radix(&digest[index * 2..index * 2 + 2], 16)?;
            }
            ensure!(
                by_key
                    .insert(
                        key.to_owned(),
                        Entry {
                            size,
                            digest: decoded
                        }
                    )
                    .is_none(),
                "duplicate archive manifest key"
            );
        }
        Ok(Self {
            root,
            digest: Sha256::digest(&bytes).into(),
            entries: by_key,
        })
    }

    fn load(&self, key: &str) -> Result<(&Entry, Vec<u8>)> {
        let entry = self
            .entries
            .get(key)
            .context("expected attachment is absent from archive manifest")?;
        ensure!(
            entry.size <= MAX_FILE_BYTES,
            "manifest attachment exceeds the supported size"
        );
        let path = self
            .root
            .join(key.strip_prefix("./").context("invalid attachment key")?);
        let resolved = path.canonicalize().map_err(|_| {
            anyhow::anyhow!("expected archive attachment file is missing or unreadable")
        })?;
        ensure!(
            resolved == path,
            "archive attachment path resolves outside its manifest location"
        );
        let bytes = read_bounded(&resolved, entry.size)?;
        ensure!(
            bytes.len() as u64 == entry.size,
            "archive attachment length differs from manifest"
        );
        let actual: [u8; 32] = Sha256::digest(&bytes).into();
        ensure!(
            actual == entry.digest,
            "archive attachment SHA-256 differs from manifest"
        );
        Ok((entry, bytes))
    }
}

fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let metadata = path
        .symlink_metadata()
        .map_err(|_| anyhow::anyhow!("archive input is missing or unreadable"))?;
    ensure!(metadata.is_file(), "archive input must be a regular file");
    ensure!(
        metadata.len() <= limit,
        "archive input exceeds expected length"
    );
    let file = File::open(path).map_err(|_| anyhow::anyhow!("could not open archive input"))?;
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| anyhow::anyhow!("could not read archive input"))?;
    ensure!(
        bytes.len() as u64 <= limit,
        "archive input exceeds expected length"
    );
    Ok(bytes)
}

#[derive(Default)]
pub(crate) struct MediaResults {
    pub verified: u64,
    pub declared_size_differences: u64,
    pub updated: u64,
}

pub(crate) async fn sync(
    source: &mut MySqlConnection,
    target: &mut PgConnection,
    dataset: Dataset,
    mode: Mode,
    input: Option<&MediaInput>,
) -> Result<MediaResults> {
    let mut offset = 0;
    let mut results = MediaResults::default();
    loop {
        let rows = sqlx::query(dataset.query)
            .bind(BATCH_SIZE)
            .bind(offset)
            .fetch_all(&mut *source)
            .await
            .map_err(|_| anyhow::anyhow!("could not read attachment references"))?;
        if rows.is_empty() {
            break;
        }
        offset += rows.len() as i64;
        for row in rows {
            let guild: String = row.try_get("guild_id")?;
            let attachment: String = row.try_get("attachment_id")?;
            let key: Option<String> = row.try_get("media_key")?;
            let expected = if let Some(key) = key {
                let input = input.context(
                    "stored attachments require a private archive manifest and media root",
                )?;
                let (entry, bytes) = input.load(&key)?;
                results.verified += 1;
                let declared: String = row.try_get("byte_size")?;
                results.declared_size_differences +=
                    u64::from(declared.parse::<u64>()? != entry.size);
                Some((entry, input.digest, bytes))
            } else {
                None
            };
            if mode != Mode::DryRun {
                results.updated +=
                    verify_target(target, mode, &guild, &attachment, expected).await?;
            }
        }
    }
    Ok(results)
}

async fn verify_target(
    target: &mut PgConnection,
    mode: Mode,
    guild: &str,
    attachment: &str,
    expected: Option<(&Entry, [u8; 32], Vec<u8>)>,
) -> Result<u64> {
    let (length, sha, manifest, bytes) = match &expected {
        Some((entry, manifest, bytes)) => (
            Some(entry.size as i64),
            Some(entry.digest.as_slice()),
            Some(manifest.as_slice()),
            Some(bytes.as_slice()),
        ),
        None => (None, None, None, None),
    };
    if matches_target(&mut *target, guild, attachment, length, sha, manifest).await? {
        return Ok(0);
    }
    ensure!(
        mode == Mode::Apply,
        "destination archive attachment value or checksum mismatch"
    );
    let written = sqlx::query(
        "UPDATE public.archived_attachments SET actual_byte_size = $3, media_sha256 = $4,
                 manifest_sha256 = $5, media_bytes = $6
         WHERE guild_id = $1 AND attachment_id = $2",
    )
    .bind(guild)
    .bind(attachment)
    .bind(length)
    .bind(sha)
    .bind(manifest)
    .bind(bytes)
    .execute(&mut *target)
    .await
    .map_err(|_| anyhow::anyhow!("could not write verified archive attachment"))?
    .rows_affected();
    ensure!(
        matches_target(target, guild, attachment, length, sha, manifest).await?,
        "destination archive attachment value or checksum mismatch"
    );
    Ok(written)
}

async fn matches_target(
    target: &mut PgConnection,
    guild: &str,
    attachment: &str,
    length: Option<i64>,
    sha: Option<&[u8]>,
    manifest: Option<&[u8]>,
) -> Result<bool> {
    sqlx::query_scalar(
        "SELECT (actual_byte_size, media_sha256, manifest_sha256,
                 octet_length(media_bytes)::BIGINT, sha256(media_bytes))
                 IS NOT DISTINCT FROM ($3, $4, $5, $3, $4)
         FROM public.archived_attachments WHERE guild_id = $1 AND attachment_id = $2",
    )
    .bind(guild)
    .bind(attachment)
    .bind(length)
    .bind(sha)
    .bind(manifest)
    .fetch_one(target)
    .await
    .map_err(|_| anyhow::anyhow!("could not verify destination archive attachment"))
}
