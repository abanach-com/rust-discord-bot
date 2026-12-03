use std::{fs, path::PathBuf, process::Output};

use rusty_discord_bot::{
    datetime::Timestamp,
    session::{DashboardUser, SessionStore},
    storage::Storage,
};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

const BYTES: &[u8] = b"\x00\xff\x01\x02\r\n";

pub struct ArchiveFixture {
    pub root: PathBuf,
    pub manifest: PathBuf,
}

impl ArchiveFixture {
    pub fn new() -> Self {
        let root = std::env::temp_dir().join(format!("noctis-archive-fixture-{}", Uuid::new_v4()));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("attachments")).unwrap();
        let fixture = Self {
            manifest: root.join("frozen.tsv"),
            root,
        };
        fs::write(fixture.root.join("attachments/501"), BYTES).unwrap();
        fixture.restore_shared_link();
        fixture.restore_manifest();
        fixture
    }

    fn restore_shared_link(&self) {
        fs::hard_link(
            self.root.join("attachments/501"),
            self.root.join("attachments/502"),
        )
        .unwrap();
    }

    fn write_manifest(&self, second_digest: &str, second_size: usize) {
        let digest = format!("{:x}", Sha256::digest(BYTES));
        fs::write(
            &self.manifest,
            format!(
                "{digest}\t{}\t./attachments/501\n{second_digest}\t{second_size}\t./attachments/502\n",
                BYTES.len()
            ),
        )
        .unwrap();
    }

    fn restore_manifest(&self) {
        self.write_manifest(&format!("{:x}", Sha256::digest(BYTES)), BYTES.len());
    }

    pub async fn assert_failed_replays(&self, target: &PgPool, run: &impl Fn(&str) -> Output) {
        fs::remove_file(self.root.join("attachments/502")).unwrap();
        rejected(
            run("--apply"),
            "expected archive attachment file is missing",
            target,
        )
        .await;
        self.restore_shared_link();

        self.write_manifest(&format!("{:x}", Sha256::digest(BYTES)), BYTES.len() + 1);
        rejected(
            run("--apply"),
            "archive attachment length differs from manifest",
            target,
        )
        .await;

        self.write_manifest(&format!("{:x}", Sha256::digest(b"wrong")), BYTES.len());
        rejected(
            run("--apply"),
            "archive attachment SHA-256 differs from manifest",
            target,
        )
        .await;

        let digest = format!("{:x}", Sha256::digest(BYTES));
        fs::write(
            &self.manifest,
            format!("{digest}\t{}\t./attachments/501\n", BYTES.len()),
        )
        .unwrap();
        rejected(
            run("--apply"),
            "expected attachment is absent from archive manifest",
            target,
        )
        .await;
        self.restore_manifest();
    }

    pub async fn assert_checksums(&self, target: &PgPool) {
        let manifest_digest = Sha256::digest(fs::read(&self.manifest).unwrap());
        let file_digest = Sha256::digest(BYTES);
        let entries: Vec<(String, i64, Option<i64>, bool, bool, bool)> = sqlx::query_as(
            "SELECT attachment_id, byte_size, actual_byte_size, media_sha256 = $1,
                      manifest_sha256 = $2, media_bytes = $3
             FROM public.archived_attachments WHERE source_stored ORDER BY attachment_id",
        )
        .bind(file_digest.as_slice())
        .bind(manifest_digest.as_slice())
        .bind(BYTES)
        .fetch_all(target)
        .await
        .unwrap();
        assert_eq!(
            entries,
            [
                ("501".to_owned(), 90, Some(6), true, true, true),
                ("502".to_owned(), 6, Some(6), true, true, true),
            ]
        );
        assert!(
            sqlx::query_scalar::<_, bool>(
                "SELECT expires_at - created_at = interval '3 days' AND media_bytes IS NULL
                 FROM public.archived_attachments WHERE attachment_id = '503'"
            )
            .fetch_one(target)
            .await
            .unwrap()
        );
        assert_eq!(super::count(target, "archived_attachments").await, 3);
    }
}

impl Drop for ArchiveFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

async fn rejected(output: Output, expected: &str, target: &PgPool) {
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains(expected), "{error}");
    for table in [
        "guilds",
        "archived_messages",
        "archived_attachments",
        "noctis_etl_runs",
    ] {
        assert_eq!(super::count(target, table).await, 0, "{table}");
    }
}

pub async fn assert_archive_privacy(store: &Storage, target: &PgPool, guild_id: &str) {
    let sessions = SessionStore::memory();
    for (session, user) in [
        ("fixture-archive-author", "1113"),
        ("fixture-archive-other", "1114"),
    ] {
        sessions
            .save_session(
                session,
                DashboardUser {
                    id: user.to_owned(),
                    username: "Synthetic only".to_owned(),
                    avatar: None,
                    global_name: None,
                },
                Vec::new(),
                "fixture-archive-csrf".to_owned(),
                Timestamp::now() + jiff::SignedDuration::from_secs(3_600),
                None,
            )
            .await
            .unwrap();
    }
    let own = "fixture-archive-author";
    let other = "fixture-archive-other";
    assert_eq!(
        store
            .export_noctis_archive_attachment(&sessions, own, guild_id, "501")
            .await
            .unwrap()
            .as_deref(),
        Some(BYTES)
    );
    for (viewer, scope, attachment) in [
        (other, guild_id, "501"),
        (own, "231", "501"),
        (own, guild_id, "503"),
    ] {
        assert!(
            store
                .export_noctis_archive_attachment(&sessions, viewer, scope, attachment)
                .await
                .unwrap()
                .is_none()
        );
    }
    assert!(
        store
            .export_noctis_archive_attachment(&sessions, "missing-session", guild_id, "501")
            .await
            .is_err()
    );

    let own_quote = store
        .export_noctis_archive_reply(&sessions, own, guild_id, "891")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(own_quote.message_id, "889");
    assert_eq!(
        own_quote.content.as_deref(),
        Some("Synthetic original author")
    );
    for (viewer, message) in [(other, "890"), (own, "890"), (own, "892")] {
        assert!(
            store
                .export_noctis_archive_reply(&sessions, viewer, guild_id, message)
                .await
                .unwrap()
                .is_none()
        );
    }
    let exported = store
        .export_noctis_user_data(guild_id, "1113")
        .await
        .unwrap();
    assert_eq!(exported["archived_attachments"].len(), 2);
    let scopes = serde_json::to_string(&exported).unwrap();
    for private in [
        "fixture third-party embed",
        "reply_message_id",
        "media_sha256",
        "manifest_sha256",
        "media_bytes",
        "example.invalid",
    ] {
        assert!(!scopes.contains(private));
    }
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT reply_message_id = '889' AND reply_import_status = 'verified_at_import'
             FROM public.archived_messages WHERE message_id = '890'"
        )
        .fetch_one(target)
        .await
        .unwrap()
    );

    store.erase_guild_user_data(guild_id, "1113").await.unwrap();
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT reply_message_id IS NULL AND reply_import_status = 'verified_at_import'
             FROM public.archived_messages WHERE message_id = '890'"
        )
        .fetch_one(target)
        .await
        .unwrap()
    );
    assert_eq!(super::count(target, "archived_attachments").await, 1);
    assert_eq!(
        store
            .export_noctis_archive_attachment(&sessions, other, guild_id, "502")
            .await
            .unwrap()
            .as_deref(),
        Some(BYTES)
    );

    // At the attachment's deadline, it expires independently of its still-retained parent.
    let due = sqlx::query_scalar::<_, Timestamp>(
        "SELECT expires_at FROM public.archived_attachments WHERE attachment_id = '502'",
    )
    .fetch_one(target)
    .await
    .unwrap();
    store
        .expire_noctis_guild_archive(due - jiff::SignedDuration::from_secs(1), 1)
        .await
        .unwrap();
    assert_eq!(super::count(target, "archived_attachments").await, 1);
    assert!(store.expire_noctis_guild_archive(due, 1).await.unwrap());
    assert_eq!(super::count(target, "archived_attachments").await, 0);
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM public.archived_messages WHERE message_id = '890')"
        )
        .fetch_one(target)
        .await
        .unwrap()
    );
    assert!(!store.expire_noctis_guild_archive(due, 1).await.unwrap());
}
