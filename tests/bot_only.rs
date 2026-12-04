#![cfg(target_os = "linux")]

use std::{collections::HashSet, fs, path::Path, process::Stdio, time::Duration};

use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    process::Command,
    time::timeout,
};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(20);

fn bot(workdir: &Path) -> Command {
    // Keep the child independent of the developer's credentials and dotenv files.
    fs::write(workdir.join(".env"), "").unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_rusty-discord-bot"));
    command
        .current_dir(workdir)
        .env_clear()
        .env(
            "SCRIPTS_DIR",
            Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts"),
        )
        .env("DASHBOARD_BIND", "127.0.0.1:0")
        .kill_on_drop(true);
    command
}

fn assert_no_listening_tcp_sockets(pid: u32) {
    let process = format!("/proc/{pid}");
    let socket_inodes: HashSet<_> = fs::read_dir(format!("{process}/fd"))
        .unwrap()
        .filter_map(|entry| fs::read_link(entry.ok()?.path()).ok())
        .filter_map(|link| {
            link.to_str()?
                .strip_prefix("socket:[")?
                .strip_suffix(']')?
                .parse::<u64>()
                .ok()
        })
        .collect();
    for table in ["tcp", "tcp6"] {
        let contents = fs::read_to_string(format!("{process}/net/{table}")).unwrap();
        for line in contents.lines().skip(1) {
            let columns: Vec<_> = line.split_whitespace().collect();
            if columns[3] == "0A" {
                let inode = columns[9].parse::<u64>().unwrap();
                assert!(
                    !socket_inodes.contains(&inode),
                    "unexpected TCP listener: {line}"
                );
            }
        }
    }
}

#[tokio::test]
async fn bot_only_offline_loads_lua_shuts_down_and_restarts_without_http() {
    let workdir = tempfile::tempdir().unwrap();
    for (signal, expected_log) in [("-TERM", "received SIGTERM"), ("-INT", "received SIGINT")] {
        let mut child = bot(workdir.path())
            .arg("--bot-only")
            .env("RUST_LOG", "rusty_discord_bot=info")
            .env("OFFLINE_MODE", "true")
            .env("DASHBOARD_BIND", "invalid address")
            .env("SESSION_COOKIE_SECURE", "invalid boolean")
            .env("SESSION_TTL_SECONDS", "invalid duration")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let pid = child.id().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut startup = String::new();
        timeout(STARTUP_TIMEOUT, async {
            while !startup.contains("skipping live Discord Gateway connection") {
                assert_ne!(
                    stdout.read_line(&mut startup).await.unwrap(),
                    0,
                    "{startup}"
                );
            }
        })
        .await
        .unwrap();
        assert!(
            startup.contains("bot-only mode loaded Lua modules"),
            "{startup}"
        );
        assert_no_listening_tcp_sockets(pid);
        assert!(child.try_wait().unwrap().is_none());
        let status = Command::new("kill")
            .args([signal, &pid.to_string()])
            .status()
            .await
            .unwrap();
        assert!(status.success());

        let mut shutdown = String::new();
        let (output, read) = timeout(STARTUP_TIMEOUT, async {
            tokio::join!(
                child.wait_with_output(),
                stdout.read_to_string(&mut shutdown)
            )
        })
        .await
        .unwrap();
        let output = output.unwrap();
        read.unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(shutdown.contains(expected_log), "{shutdown}");
        assert!(
            shutdown.contains("rusty-discord-bot graceful shutdown complete"),
            "{shutdown}"
        );
    }
}

#[tokio::test]
async fn bot_only_preserves_online_validation_and_operator_dispatch() {
    let workdir = tempfile::tempdir().unwrap();
    type StartupCase = (
        &'static [&'static str],
        &'static [(&'static str, &'static str)],
        &'static str,
    );
    let cases: [StartupCase; 8] = [
        (&["--bot-only"], &[], "DISCORD_APPLICATION_ID is required"),
        (
            &["--bot-only"],
            &[("DISCORD_APPLICATION_ID", "0")],
            "DISCORD_APPLICATION_ID must be nonzero",
        ),
        (
            &["--bot-only"],
            &[("DISCORD_APPLICATION_ID", "1")],
            "DISCORD_TOKEN is required",
        ),
        (
            &["--bot-only"],
            &[
                ("DISCORD_APPLICATION_ID", "1"),
                ("DISCORD_TOKEN", "dummy-fixture"),
                ("LUA_MAX_PARALLEL", "0"),
            ],
            "LUA_MAX_PARALLEL must be greater than zero",
        ),
        (
            &["--bot-only"],
            &[
                ("OFFLINE_MODE", "true"),
                ("DATABASE_URL", "postgres://127.0.0.1:1/fixture"),
            ],
            "PostgreSQL ticket storage requires TRANSCRIPT_KEYRING",
        ),
        (
            &["--bot-only"],
            &[
                ("OFFLINE_MODE", "true"),
                ("DATABASE_URL", "postgres://127.0.0.1:1/fixture"),
                ("TICKET_TRANSCRIPTS_DISABLED", "true"),
            ],
            "PostgreSQL storage requires INTEGRATION_CREDENTIAL_KEYRING",
        ),
        (
            &[],
            &[
                ("DISCORD_APPLICATION_ID", "1"),
                ("DISCORD_TOKEN", "dummy-fixture"),
            ],
            "DISCORD_CLIENT_SECRET is required",
        ),
        (
            &["--noctis-recurring", "status"],
            &[],
            "DATABASE_URL is required",
        ),
    ];
    for (args, vars, expected) in cases {
        let output = timeout(
            STARTUP_TIMEOUT,
            bot(workdir.path())
                .args(args)
                .envs(vars.iter().copied())
                .output(),
        )
        .await
        .unwrap()
        .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{args:?} unexpectedly started");
        assert!(stderr.contains(expected), "{args:?}: {stderr}");
    }
}
