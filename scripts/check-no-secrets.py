#!/usr/bin/env python3
"""Scan tracked and untracked non-ignored repository files for accidental secrets or sensitive data."""

from __future__ import annotations

import pathlib
import re
import subprocess
import sys

REPO_ROOT = pathlib.Path(__file__).resolve().parent.parent

FORBIDDEN_FILENAMES = {
    ".env",
    ".env.local",
    ".env.production",
    "config.lua",
    "id_ed25519",
    "id_rsa",
}

FORBIDDEN_EXTENSIONS = {".pem", ".key", ".p12", ".pfx", ".sqlite", ".db", ".sql.gz", ".dump"}

SECRET_PATTERNS: list[tuple[str, re.Pattern[str]]] = [
    ("Discord bot token shape", re.compile(r"[MN][A-Za-z\d]{23,28}\.[\w-]{6}\.[\w-]{27,}")),
    ("Private key header", re.compile(r"-----BEGIN (?:OPENSSH |RSA |EC |DSA )?PRIVATE KEY-----")),
    ("GitHub personal access token", re.compile(r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{30,}\b")),
    ("Database URL with non-placeholder password", re.compile(r"(?:postgres(?:ql)?|mysql|mariadb)://[^:\s/]+:(?!<|rusty_discord_bot|zuckerbot|fixture-|\$\{)[^@\s]{6,}@")),
    ("Google/Gemini API key", re.compile(r"\bAIza[0-9A-Za-z_-]{35}\b")),
    ("Hardcoded POESESSID cookie", re.compile(r"POESESSID\s*[=:]\s*[0-9a-fA-F]{24,}")),
    ("64-hex non-example encryption key assignment", re.compile(r"^(?:TRANSCRIPT_ENCRYPTION_KEY|INTEGRATION_CREDENTIAL_KEY)\s*=\s*[0-9a-fA-F]{64}\b", re.MULTILINE)),
]

TEXT_EXTENSIONS = {
    ".rs", ".lua", ".sql", ".md", ".toml", ".yaml", ".yml", ".json", ".xml",
    ".js", ".ts", ".svelte", ".css", ".html", ".sh", ".ps1", ".py", ".txt", ".example",
}


def list_candidate_files() -> list[pathlib.Path]:
    res = subprocess.run(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard"],
        cwd=REPO_ROOT,
        capture_output=True,
        text=True,
        check=True,
    )
    files: list[pathlib.Path] = []
    for rel in res.stdout.splitlines():
        rel = rel.strip()
        if not rel:
            continue
        p = REPO_ROOT / rel
        if p.is_file():
            files.append(p)
    return files


def main() -> int:
    findings: list[str] = []
    for path in list_candidate_files():
        rel = path.relative_to(REPO_ROOT).as_posix()
        name = path.name.lower()
        if name in FORBIDDEN_FILENAMES:
            findings.append(f"{rel}: forbidden sensitive filename")
            continue
        if any(name.endswith(ext) for ext in FORBIDDEN_EXTENSIONS):
            findings.append(f"{rel}: forbidden sensitive extension")
            continue
        if path.suffix.lower() not in TEXT_EXTENSIONS and path.name != "Dockerfile":
            continue
        if rel == "scripts/check-no-secrets.py":
            continue
        try:
            text = path.read_text(encoding="utf-8", errors="ignore")
        except OSError as exc:
            findings.append(f"{rel}: unreadable ({exc})")
            continue
        for label, pattern in SECRET_PATTERNS:
            if pattern.search(text):
                findings.append(f"{rel}: matched {label}")

    if findings:
        print("SECRET HYGIENE CHECK FAILED:", file=sys.stderr)
        for item in findings:
            print(f"  - {item}", file=sys.stderr)
        return 1

    print("PASS: No secrets or forbidden sensitive files detected.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
