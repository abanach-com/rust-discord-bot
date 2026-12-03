#!/usr/bin/env python3
"""Scan local files, staged changes and unpublished Git revisions for sensitive data.

The rules recognize common literal formats and contextual indicators. Review
deployment-specific hostnames, proprietary data and opaque archives separately.
"""

from __future__ import annotations

import argparse
import ipaddress
import json
import pathlib
import re
import subprocess
import sys
from collections.abc import Iterable, Iterator

REPO_ROOT = pathlib.Path(__file__).resolve().parent.parent
FORBIDDEN_SUFFIXES = (
    ".pem", ".key", ".p12", ".pfx", ".sqlite", ".sqlite3", ".db",
    ".dump", ".dmp", ".bak", ".sql.gz", ".sql.bz2", ".sql.xz",
    ".sql.zst", ".sql.zip", ".sql.7z", ".sql.tar", ".sql.tgz",
)
ENV_EXAMPLES = {".env.example", ".env.sample", ".env.template"}
RULES = {
    "Discord bot token": r"\b[MN][A-Za-z0-9_-]{23,28}\.[\w-]{6}\.[\w-]{27,}\b",
    "Discord webhook credential": (
        r"https?://(?:[\w-]+\.)?discord(?:app)?\.com/api/(?:v\d+/)?"
        r"webhooks/\d+/[\w-]{20,}"
    ),
    "Private key header": r"-----BEGIN (?:OPENSSH |RSA |EC |DSA |ENCRYPTED )?PRIVATE KEY-----",
    "GitHub token": r"\b(?:(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{30,}|github_pat_[\w]{30,})\b",
    "Google/Gemini API key": r"\bAIza[0-9A-Za-z_-]{35}\b",
    "SQL statement with hardcoded password": (
        r"(?im)^[ \t]*(?:CREATE|ALTER)[ \t]+(?:ROLE|USER)[ \t]+[^;\r\n]+"
        r"""\b(?:PASSWORD|IDENTIFIED[ \t]+BY)[ \t]+['"][^'"\r\n]+['"]"""
    ),
    "SQL dump signature": (
        r"(?im)^[ \t]*(?:--[ \t]*(?:PostgreSQL database (?:cluster )?dump|"
        r"(?:MariaDB|MySQL) dump|SQLite dump)\b|"
        r"/\*![0-9]+[ \t]+(?:SET|ALTER TABLE)\b|"
        r"COPY[ \t]+[^;\r\n]+[ \t]+FROM[ \t]+stdin[ \t]*;|"
        r"LOCK TABLES[ \t]+[^;\r\n]+[ \t]+WRITE[ \t]*;)"
    ),
}
RULES = {label: re.compile(pattern) for label, pattern in RULES.items()}

ASSIGNMENT = r"""["']?[ \t]*[:=][ \t]*["']?"""
CREDENTIAL = re.compile(
    r"(?<!\$\{)\b(?P<key>poesessid|(?:[\w-]+[_-])?client[_-]?secret|"
    r"(?:(?:discord|poe|oauth2?)[_-])?(?:access|refresh)[_-]?token|"
    r"(?:discord|bot)[_-]token|(?:transcript_encryption|integration_credential)_key|"
    r"(?:postgres|mariadb|mysql|db|database)[_-]password|pgpassword|mysql_pwd)"
    + ASSIGNMENT
    + r"(?P<value>\$\{\{[^}\r\n]*\}\}|\$\{[^}\r\n]*\}|<[^>\r\n]*>|"
    r"[A-Za-z0-9_~!%+./*:@$?=-]+)(?![\w.(])",
    re.IGNORECASE,
)
DATABASE_URL = re.compile(
    r"\b(?:postgres(?:ql)?|mysql|mariadb)://[^:/@\s]+:"
    r"(?P<password>[^@\s]+)@(?P<host>\[[0-9a-fA-F:.]+\]|\$\{[^}\r\n]+\}|[\w.-]+)",
    re.IGNORECASE,
)
VERSION_TEXT = re.compile(r"""\b(?:version|release)[ \t:=\x60"']+$""", re.IGNORECASE)
IPV4 = re.compile(r"(?<![\w.])(?:[0-9]{1,3}\.){3}[0-9]{1,3}(?![\w]|\.\w)")
# Keep IPv6 candidates on token boundaries in dotted addresses and workflow commands.
IPV6 = re.compile(
    r"(?<![\w:.])(?:[0-9a-fA-F]{0,4}:){2,}[0-9a-fA-F:]*(?:\.[0-9]{1,3}){0,3}"
    r"(?![\w:]|\.\w|-[A-Za-z]|\{)"
)
DOCUMENTATION_NETWORKS = tuple(map(ipaddress.ip_network, (
    "192.0.2.0/24", "198.51.100.0/24", "203.0.113.0/24", "2001:db8::/32",
)))
# Exact addresses used in network policy and its fixtures.
POLICY_ADDRESSES = {
    "10.0.0.0", "172.16.0.0", "172.31.255.255", "192.168.0.0", "169.254.0.0",
    "100.64.0.0", "192.0.0.0", "198.18.0.0", "224.0.0.0", "240.0.0.0",
    "255.255.255.255", "169.254.169.254", "fc00::", "fe80::", "ff00::",
    "fc00::1", "fe80::1",
}
NETWORK_FIXTURES = {
    # Docker bridge defaults in the example and its isolated recovery test.
    "deploy/vps.env.example": {"172.30.240.0", "172.30.240.1"},
    "tests/vps-backup-rehearsal.sh": {"172.31.253.0", "172.31.253.1"},
    "tests/web.rs": {"10.0.0.5"},
    "src/storage/mod.rs": {"10.0.0.5"},
    "src/config.rs": {"10.0.0.1"},
    "src/discord/music.rs": {
        "10.0.0.1", "172.16.0.1", "192.168.1.1", "8.8.8.8", "2001:4860:4860::8888",
    },
    "src/integrations/mod.rs": {
        "10.0.0.1", "192.168.1.1", "8.8.8.8", "1.1.1.1", "fe80::1",
        "fc00::1", "2606:4700:4700::1111",
    },
    "src/web/auth.rs": {"10.0.0.1", "8.8.8.8", "192.168.1.100"},
    "tests/music_egress.rs": {"172.16.0.1", "192.168.1.1", "10.0.0.1"},
    "tests/phase2_suite.rs": {"8.8.8.8", "10.0.0.1"},
    "tests/phase4_suite.rs": {"192.168.1.1", "10.0.0.1", "2606:4700:4700::1111"},
}
HOST = r"[A-Za-z0-9][A-Za-z0-9-]*(?:\.[A-Za-z0-9][A-Za-z0-9-]*)*"
HOST_ASSIGNMENT = re.compile(
    r"\b(?P<key>(?:vps|ssh|deploy(?:ment)?|production|prod|database|db|postgres|mysql|mariadb)"
    r"[_-](?:host(?:name)?|endpoint|ip(?:v[46])?))\b" + ASSIGNMENT
    + rf"(?:[a-z]+://)?(?:[\w.-]+@)?(?P<host>{HOST})",
    re.IGNORECASE,
)
REMOTE_LOGIN = re.compile(
    rf"\b(?:(?P<scheme>ssh://)|(?:ssh|scp|sftp)[ \t]+)(?P<login>[\w.-]+@)?(?P<host>{HOST})",
    re.IGNORECASE,
)
PROVIDER_NAME = re.compile(
    r"(?:[a-z0-9-]+\.)+(?:contaboserver\.net|ovh\.net|your-server\.de|"
    r"stratoserver\.net|vultrusercontent\.com|compute\.amazonaws\.com|digitalocean\.com)\b|"
    r"\b(?:vps\d*|vps-[a-z0-9-]+|[a-z0-9-]+-vps\d*)(?:\.[a-z0-9-]+)+\b",
    re.IGNORECASE,
)
EMAIL = re.compile(r"(?<![\w.%+/-])[\w.%+-]+@(?:[\w-]+\.)+[\w-]*[a-zA-Z][\w-]*")
URL_USERINFO = re.compile(r"://[^/@\s\x60\"']*$")
PHONE = re.compile(
    r"\b(?:phone(?:_number)?|mobile(?:_number)?|telephone)\b" + ASSIGNMENT
    + r"(?P<value>\+?[0-9](?:[0-9 ().-]{5,}[0-9]))",
    re.IGNORECASE,
)
PII_FIELD = re.compile(
    r"\b(?:real_name|legal_name|full_name|home_address|street_address|"
    r"social_security_number|ssn|pesel|national_id)\b" + ASSIGNMENT
    + r"""(?P<value>[^"'\r\n\x60,}{]+)""",
    re.IGNORECASE,
)
SNOWFLAKE = re.compile(r"(?<![A-Za-z0-9])[0-9]{17,20}(?![A-Za-z0-9])")
# Long runs, ordered digits and deliberately repeated blocks used by fixtures.
SYNTHETIC_ID = re.compile(
    r"(?:[0-9]{0,3}([0-9])\1{9,}[0-9]{0,5}|"
    r"(?:([0-9])\2{2}){6}|(?:([0-9])\3{3}){4}[0-9]{1,3}|"
    r"(?:([0-9])\4{2}){5}([0-9])\5[0-9]?|"
    r"[0-9]{0,3}(?:1234567890|9876543210)[0-9]{5,9})"
)
ID_FIXTURES = {
    "tests/vps-backup-rehearsal.sh": {2**63, 2**64 - 1},
    # JavaScript safe-integer boundary tests and Steam ID parser examples.
    "docs/lua/testing.md": {2**53 * 100 + 101},
    "src/storage/mod.rs": {2**53 * 100 + 791},
    "tests/postgres_integration.rs": {2**53 * 100 + i for i in range(791, 794)},
    "src/integrations/oauth.rs": {76561198 * 10**9},
    "tests/phase3_suite.rs": {76561198 * 10**9},
    "tests/phase4_suite.rs": {76561198 * 10**9 + 1},
    # These parity cases exercise the upper bound of a string-backed unsigned ID.
    "tests/fixtures/noctis/mariadb_member_xp.json": {2**64 - 1, 2**64 - 2},
    "tests/fixtures/noctis/message_xp.json": {2**64 - 2},
    "tools/noctis-migrator/tests/source_fixture.sql": {2**64 - i for i in range(1, 8)},
}

# Exact dummy values used by existing Rust tests.
CREDENTIAL_FIXTURES = {
    "tests/vps-backup-rehearsal.sh": {
        ("discord_token", "offline"), ("discord_client_secret", "offline"),
    },
    "src/config.rs": {
        ("discord_client_secret", "fixture-discord-client-secret-67890"),
        ("discord_client_secret", "secret"),
        ("discord_token", "dummy_token"),
        ("discord_token", "fixture-discord-token-secret-12345"),
        ("discord_token", "mock"),
        ("discord_token", "offline"),
        ("discord_token", "real_discord_bot_token_123"),
    },
    "src/web/auth.rs": {
        ("discord_client_secret", "secret"),
        ("discord_token", "dummy-token"),
    },
    "tests/ai_metering_authoritative_suite.rs": {
        ("discord_client_secret", "secret"),
        ("discord_token", "dummy-token"),
    },
    "tests/discord_isolation_and_hierarchy.rs": {
        ("discord_client_secret", "secret"),
        ("discord_token", "dummy_token"),
        ("discord_token", "test_bot_token"),
    },
    "tests/integration_credential_backfill.rs": {
        ("discord_client_secret", "fixture-client-secret"),
        ("discord_token", "dummy-token"),
    },
    "tests/moderation_cases.rs": {
        ("discord_client_secret", "secret"),
        ("discord_token", "dummy_token"),
    },
    "tests/music_egress.rs": {
        ("discord_client_secret", "secret"),
        ("discord_token", "dummy_token"),
    },
    "tests/operations.rs": {
        ("discord_client_secret", "secret"),
        ("discord_token", "Bot.ActualDiscordTokenForProductionDeployment"),
        ("discord_token", "dummy_token"),
        ("discord_token", "nonfunctional.test.token"),
    },
    "tests/phase2_suite.rs": {
        ("discord_client_secret", "secret"),
        ("discord_token", "dummy-token"),
        ("discord_token", "live_bot_token_production_secret"),
    },
    "tests/phase3_suite.rs": {
        ("discord_client_secret", "secret"),
        ("discord_token", "dummy-token"),
    },
    "tests/phase4_suite.rs": {
        ("discord_client_secret", "secret"),
        ("discord_token", "dummy-token"),
        ("discord_token", "live_bot_token_production_valid"),
    },
    "tests/phase5_audit_fixes_suite.rs": {
        ("discord_client_secret", "secret"),
        ("discord_token", "dummy-token"),
    },
    "tests/privacy_dataset_registry_suite.rs": {
        ("discord_client_secret", "secret"),
        ("discord_token", "dummy-token"),
    },
    "tests/security_privacy_workflow_suite.rs": {
        ("discord_client_secret", "secret"),
        ("discord_token", "dummy-token"),
    },
    "tests/tickets.rs": {
        ("discord_client_secret", "secret"),
        ("discord_token", "dummy_token"),
    },
    "tests/web.rs": {
        ("access_token", "ACCESS_SECRET_VAL"),
        ("access_token", "DEMO_ACCESS_NOT_REAL"),
        ("access_token", "HISTORIC_ACCESS_TOKEN"),
        ("client_secret", "CLIENT_SECRET_VAL"),
        ("client_secret", "DEMO_CLIENT_SECRET_NOT_REAL"),
        ("client_secret", "HISTORIC_CLIENT_SECRET"),
        ("discord_client_secret", "secret"),
        ("discord_token", "dummy-token"),
        ("discord_token", "live_bot_token_autorole_test_secret"),
        ("discord_token", "live_bot_token_concurrent_delivery_secret"),
        ("discord_token", "live_bot_token_diagnostics_test"),
        ("discord_token", "live_bot_token_n_plus_one_secret"),
        ("discord_token", "live_bot_token_production_secret"),
        ("discord_token", "live_bot_token_recruitment_sec_secret"),
        ("discord_token", "live_bot_token_review_role_secret"),
        ("discord_token", "live_bot_token_thread_test_secret"),
        ("refresh_token", "DEMO_REFRESH_NOT_REAL"),
        ("refresh_token", "REFRESH_SECRET_VAL"),
    },
}

PLACEHOLDERS = {
    "redacted", "example", "placeholder", "changeme", "change-me", "your-token",
    "your_token", "your-client-secret", "your_client_secret", "your-password",
    "your_password", "replace-me", "replace_me", "your-vps-host", "your_vps_host", "...",
}
TEMPLATE = re.compile(r"\$\{\{[^}\r\n]*\}\}|\$\{[^}\r\n]*\}|\$[A-Z_][A-Z_0-9]*|<[^>\r\n]+>")
FILE_SUFFIX = re.compile(r"\.(?:md|rs|yml|yaml|toml|json|lua|sh|py|txt|example)$", re.IGNORECASE)
CONFIG_FILE_SUFFIX = (".env", ".yaml", ".yml", ".service", ".timer", ".mount")


def example_host(host: str) -> bool:
    host = host.lower().rstrip(".")
    return (
        host in {"localhost", "example", "example.com", "example.net", "example.org"}
        or host.endswith((".localhost", ".example", ".test", ".invalid",
                          ".example.com", ".example.net", ".example.org"))
    )


def placeholder(value: str) -> bool:
    return value.lower() in PLACEHOLDERS or TEMPLATE.fullmatch(value) is not None


def fixture_password(path: str, password: str, host: str) -> bool:
    if placeholder(password):
        return True
    if path in {".env.example", "compose.override.yaml.example"}:
        return password == "rusty_discord_bot" and host in {"postgres", "127.0.0.1", "localhost"}
    if path in {".github/workflows/ci.yml", "docs/DEVELOPMENT.md"}:
        return password == "zuckerbot" and host == "127.0.0.1"
    if path in {"tests/phase4_suite.rs", "tests/tickets.rs"}:
        return password == "dummy" and host in {"127.0.0.1", "localhost"}
    return (
        path in {"src/config.rs", "tests/postgres_integration.rs"}
        and host in {"127.0.0.1", "localhost"}
        and password.startswith("fixture-")
    )


def example_address(value: str, path: str) -> bool:
    try:
        address = ipaddress.ip_address(value)
    except ValueError:
        return True  # A version number or another string that resembles an address.
    if isinstance(address, ipaddress.IPv6Address) and (
        address.ipv4_mapped is not None or (value.startswith("::") and "." in value)
    ):
        address = ipaddress.IPv4Address(int(address) & 0xFFFFFFFF)
    return (
        address.is_unspecified
        or address.is_loopback
        or any(address in network for network in DOCUMENTATION_NETWORKS)
        or str(address) in POLICY_ADDRESSES
        or str(address) in NETWORK_FIXTURES.get(path, ())
        or path == "scripts/check-no-secrets.py"
        and any(str(address) in values for values in NETWORK_FIXTURES.values())
    )


def scan_text(text: str, path: str) -> set[str]:
    findings = {label for label, pattern in RULES.items() if pattern.search(text)}
    for match in CREDENTIAL.finditer(text):
        key, value = match["key"].lower(), match["value"]
        if placeholder(value) or value in {"nil", "null", "None", "true", "false"}:
            continue
        quoted = text[match.start("value") - 1] in "\"'"
        environment = path.endswith((".example", ".env", ".yml", ".yaml", ".toml"))
        if not (quoted or environment or key == "poesessid" or match["key"].isupper()):
            continue
        if (key, value) in CREDENTIAL_FIXTURES.get(path, ()):
            continue
        if key in {"pgpassword", "postgres_password"} and path == ".github/workflows/ci.yml" and value == "zuckerbot":
            continue
        findings.add("Hardcoded credential assignment")
    if any(not fixture_password(path, m["password"], m["host"].lower())
           for m in DATABASE_URL.finditer(text)):
        findings.add("Database URL with hardcoded password")
    if any(int(m[0]) <= 2**64 - 1 and not SYNTHETIC_ID.fullmatch(m[0])
           and not (int(m[0]) == 2**63 - 1
                    and re.search(r"\bLEAST\([^()\n]*,\s*$", text[max(0, m.start() - 150):m.start()], re.I))
           and int(m[0]) not in ID_FIXTURES.get(path, ())
           for m in SNOWFLAKE.finditer(text)):
        findings.add("Possible production Discord ID")
    for pattern in (IPV4, IPV6):
        if any(not example_address(m[0], path)
               and not VERSION_TEXT.search(text[max(0, m.start() - 30):m.start()])
               for m in pattern.finditer(text)):
            findings.add("Possible infrastructure IP address")
    for pattern in (HOST_ASSIGNMENT, REMOTE_LOGIN):
        for match in pattern.finditer(text):
            host = match["host"].lower()
            has_role = (match["key"].isupper() if pattern is HOST_ASSIGNMENT
                        else bool(match["scheme"] or match["login"]))
            if not (example_host(host) or placeholder(host)) and ("." in host or has_role):
                findings.add("Possible infrastructure hostname")
    if any(not example_host(m[0]) and not m[0].lower().endswith(CONFIG_FILE_SUFFIX)
           and not (m[0].endswith(".sh")
                    and re.search(r"""(?:^|[\s`'"])tests/$""", text[max(0, m.start() - 7):m.start()]))
           for m in PROVIDER_NAME.finditer(text)):
        findings.add("Possible infrastructure hostname")
    if any(not example_host(m[0].rsplit("@", 1)[1])
           and not URL_USERINFO.search(text[max(0, m.start() - 180):m.start()])
           for m in EMAIL.finditer(text)):
        findings.add("Possible personal email address")
    if any(7 <= sum(c.isdigit() for c in m["value"]) <= 15 for m in PHONE.finditer(text)):
        findings.add("Possible personal telephone number")
    if any(not placeholder(m["value"].strip()) and m["value"].strip().lower() not in {
        "none", "null", "nil", "true", "false", "text", "string",
    } and not re.fullmatch(r"[\w.-]+/[\w.-]+", m["value"].strip())
           and (text[m.start("value") - 1] in "\"'" or m["value"].strip().isdigit())
           for m in PII_FIELD.finditer(text)):
        findings.add("Possible personal identifier or address")
    return findings


def scan_content(raw: bytes, path: str) -> set[str]:
    if raw.startswith((b"PGDMP", b"SQLite format 3\0")):
        return {"Binary database or SQL dump"}
    if raw.startswith((b"\xff\xfe", b"\xfe\xff")):
        return scan_text(raw.decode("utf-16", errors="replace"), path)
    if b"\0" in raw or raw.startswith(b"PK\x03\x04"):
        return set()
    return scan_text(raw.decode("utf-8-sig", errors="replace"), path)


def path_findings(path: str) -> set[str]:
    parts = pathlib.PurePosixPath(path).parts
    findings = set().union(*(scan_text(FILE_SUFFIX.sub("", part), "") for part in parts))
    name = pathlib.PurePosixPath(path).name.lower()
    if (name == ".env" or name.startswith(".env.") and name not in ENV_EXAMPLES
            or name in {"config.lua", "id_ed25519", "id_rsa", "id_dsa", "id_ecdsa"}):
        findings.add("Forbidden sensitive filename")
    if name.endswith(FORBIDDEN_SUFFIXES) or re.search(r"(?:^|[_.-])(?:dump|backup)\.sql$", name):
        findings.add("Forbidden sensitive extension")
    return findings


def git(*args: str) -> bytes:
    return subprocess.run(
        ["git", *args], cwd=REPO_ROOT, stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL, check=True,
    ).stdout


def decode_path(value: bytes) -> str:
    return value.decode("utf-8", errors="surrogateescape")


def report_path(path: str, source: str, content: set[str]) -> set[tuple[str, str, str]]:
    names = path_findings(path)
    # Git paths can themselves contain credentials, PII or unsafe log characters.
    shown_path = "<redacted path>" if names else json.dumps(path, ensure_ascii=True)
    return {(source, shown_path, label) for label in names | content}


def changed_blobs(raw: bytes) -> Iterator[tuple[str, bytes]]:
    entries = iter(raw.split(b"\0")[:-1])
    for metadata, path in zip(entries, entries, strict=True):
        _, mode, _, object_id, _ = metadata.split()
        if mode.startswith((b"100", b"120")):
            yield decode_path(path), object_id


def scan_worktree() -> set[tuple[str, str, str]]:
    findings = set()
    entries = git("ls-files", "-z", "--cached", "--others", "--exclude-standard")
    for entry in set(entries.split(b"\0")) - {b""}:
        path = decode_path(entry)
        file = REPO_ROOT / path
        try:
            if file.is_symlink():
                content = scan_text(file.readlink().as_posix(), path)
            elif file.is_file():
                content = scan_content(file.read_bytes(), path)
            else:
                continue
        except OSError:
            content = {"Could not read file"}
        findings.update(report_path(path, "worktree", content))
    return findings


def scan_blobs(entries: Iterable[tuple[str, str, bytes]]) -> set[tuple[str, str, str]]:
    findings = set()
    seen = set()
    with subprocess.Popen(
        ["git", "cat-file", "--batch"], cwd=REPO_ROOT,
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
    ) as process:
        for source, path, object_id in entries:
            if (path, object_id) in seen:
                continue
            seen.add((path, object_id))
            process.stdin.write(object_id + b"\n")
            process.stdin.flush()
            header = process.stdout.readline().split()
            if len(header) != 3 or header[1] != b"blob":
                raise ValueError("unreadable Git blob")
            size = int(header[2])
            raw = process.stdout.read(size)
            if len(raw) != size or process.stdout.read(1) != b"\n":
                raise ValueError("incomplete Git blob")
            findings.update(report_path(path, source, scan_content(raw, path)))
        process.stdin.close()
        if process.wait():
            raise ValueError("could not scan Git blobs")
    return findings


def revision(ref: str) -> str:
    return git("rev-parse", "--verify", "--end-of-options", ref + "^{commit}").decode().strip()


def history_entries(tip: str, commits: list[str]) -> Iterator[tuple[str, str, bytes]]:
    for commit in commits:
        changes = git("diff-tree", "--root", "-m", "--no-commit-id", "-r",
                      "--raw", "--no-abbrev", "-z", "--no-renames", "--diff-filter=AMT", commit)
        for path, object_id in changed_blobs(changes):
            yield commit, path, object_id
    for entry in git("ls-tree", "-r", "-z", tip).split(b"\0")[:-1]:
        metadata, path = entry.split(b"\t", 1)
        _, kind, object_id = metadata.split()
        if kind == b"blob":
            yield tip, decode_path(path), object_id


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ref", help="scan the Git tree at this revision")
    parser.add_argument("--base", help="also scan commits excluded by this base (default ref: HEAD)")
    args = parser.parse_args()
    try:
        if args.base is not None or args.ref is not None:
            tip = revision("HEAD" if args.ref is None else args.ref)
            commits = []
            if args.base is not None:
                commits = git("rev-list", "--reverse", tip, "^" + revision(args.base)).decode().split()
            findings = scan_blobs(history_entries(tip, commits))
            for commit in commits:
                message = git("show", "-s", "--format=%B", commit)
                findings.update((commit, "<commit message>", label)
                                for label in scan_content(message, ""))
        else:
            findings = scan_worktree()
            staged = git("diff", "--cached", "--raw", "--no-abbrev", "-z",
                         "--no-renames", "--diff-filter=AMT")
            findings.update(scan_blobs(("index", path, sha) for path, sha in changed_blobs(staged)))
    except (OSError, ValueError, subprocess.CalledProcessError):
        print("SECRET HYGIENE CHECK FAILED: could not read the requested files or Git revisions.", file=sys.stderr)
        return 2
    if findings:
        print("SECRET HYGIENE CHECK FAILED:", file=sys.stderr)
        for source, path, label in sorted(findings):
            print(f"  - {source} {path}: {label}", file=sys.stderr)
        return 1
    print("PASS: No secrets or forbidden sensitive files detected.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
