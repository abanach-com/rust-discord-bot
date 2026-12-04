use std::collections::{BTreeMap, BTreeSet};

use rusty_discord_bot::lua::{LuaEngine, LuaLimits};

const LEGACY_CATALOG: &str = include_str!("../docs/LUA_API.md");

fn catalog_rows(start: &str, end: &str) -> impl Iterator<Item = Vec<&'static str>> {
    let (_, section) = LEGACY_CATALOG.split_once(start).expect("catalog heading");
    let (table, _) = section.split_once(end).expect("next catalog heading");
    table
        .lines()
        .filter_map(|line| line.strip_prefix("| ")?.strip_suffix(" |"))
        .map(|line| line.split(" | ").collect())
        .skip(2)
}

#[tokio::test]
async fn noctis_documented_inventory_counts_names_and_lists_current_manifest_matches() {
    let mut source = BTreeMap::new();
    let mut packages = BTreeSet::new();
    let mut original_same_name_roots = 0;
    for row in catalog_rows(
        "#### Source inventory by package\n",
        "#### Remaining domain and authorization work\n",
    ) {
        let [package, same_name, other] = row.as_slice() else {
            panic!("expected a package and two name columns: {row:?}");
        };
        assert!(packages.insert(*package), "duplicate package {package}");
        for (index, column) in [same_name, other].into_iter().enumerate() {
            for name in column.split(", ").filter(|name| *name != "—") {
                assert!(source.insert(name, *package).is_none(), "duplicate {name}");
                original_same_name_roots += usize::from(index == 0);
            }
        }
    }
    assert_eq!(packages.len(), 27);
    assert_eq!(source.len(), 143);
    assert_eq!(original_same_name_roots, 21);

    let host: BTreeSet<_> = catalog_rows(
        "#### Host entries\n",
        "### Installation and interaction contexts\n",
    )
    .flat_map(|row| row[0].split('`').skip(1).step_by(2).collect::<Vec<_>>())
    .collect();
    assert_eq!(host.len(), 10);
    assert!(host.iter().all(|name| !source.contains_key(name)));
    assert_eq!(source.get("ping"), Some(&"core"));
    assert_eq!(source.get("tasks"), Some(&"scheduler"));
    assert!(host.contains("status"));

    let engine = LuaEngine::load(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts"),
        LuaLimits {
            memory_bytes: 8 * 1024 * 1024,
            instruction_limit: 250_000,
            hook_granularity: 1000,
        },
    )
    .unwrap();
    let mut candidates: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    let manifests = engine.manifests().await;
    for module in &manifests {
        for command in &module.commands {
            let (root, path) = match &command.slash_group {
                Some(root) => {
                    let leaf = command.slash_subcommand.as_deref().unwrap_or(&command.name);
                    (root.as_str(), format!("/{root} {leaf}"))
                }
                None => (command.name.as_str(), format!("/{}", command.name)),
            };
            let target = format!("{path} ({}/{})", module.id, command.name);
            for (name, kind) in [(command.name.as_str(), "name"), (root, "slash-root")]
                .into_iter()
                .chain(
                    command
                        .prefix_aliases
                        .iter()
                        .map(|alias| (alias.as_str(), "alias")),
                )
            {
                candidates
                    .entry(name)
                    .or_default()
                    .insert(format!("{kind} {target}"));
            }
        }
    }

    for alias in ["poehelp", "poeinfo"] {
        assert_eq!(
            candidates[alias],
            BTreeSet::from(["alias /poe help (poe_economy/poe_help)".to_owned()])
        );
    }

    // These translations live in the host prefix parser, outside the manifests.
    let prefix_translations = BTreeMap::from([
        ("claim", "/ticket claim (tickets/ticket)"),
        ("close", "/ticket close (tickets/ticket)"),
        ("deposit", "/bank deposit (progression/bank)"),
        ("help", "/legacy help (noctis_compat/legacy_help)"),
        ("links", "/poe links (memberlinks/poe_links)"),
        ("reloadlua", "host.command_router/reloadscripts"),
        ("reloadscripts", "host.command_router/reloadscripts"),
        ("remindme", "/remind (scheduler/remind)"),
        (
            "reptop",
            "/leaderboard metric:reputation (progression/leaderboard)",
        ),
        ("withdraw", "/bank withdraw (progression/bank)"),
    ]);
    let mut matched_lua_names = 0;
    println!("origin\tname\tRustyBot manifest matches or host prefix translations");
    for (name, package) in source
        .iter()
        .map(|(name, package)| (*name, *package))
        .chain(host.iter().map(|name| (*name, "C++ host")))
    {
        let mut matches = candidates.get(name).cloned().unwrap_or_default();
        if let Some(target) = prefix_translations.get(name) {
            matches.insert(format!("prefix translation {target}"));
        }
        matched_lua_names += usize::from(package != "C++ host" && !matches.is_empty());
        let matches = matches.into_iter().collect::<Vec<_>>().join("; ");
        println!("{package}\t{name}\t{matches}");
    }
    println!("Lua names with a manifest match or named host translation: {matched_lua_names}/143");
}
