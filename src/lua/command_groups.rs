use std::collections::{BTreeMap, HashSet};

use super::{
    LuaCommandDefinition, LuaCommandOption, LuaInstallationContext, LuaInteractionContext,
    LuaOptionKind,
};
use crate::discord::{commands::HOST_COMMAND_NAMES, operator::RELOAD_NAMES};

#[derive(Default)]
pub(super) struct CommandGroups {
    pub definitions: Vec<LuaCommandDefinition>,
    routes: BTreeMap<String, BTreeMap<String, String>>,
    aliases: BTreeMap<String, String>,
}

impl CommandGroups {
    pub fn build<'a>(
        commands: impl Iterator<Item = &'a LuaCommandDefinition>,
        max: usize,
    ) -> Result<Self, String> {
        let mut groups = Self::default();
        let mut roots = BTreeMap::new();
        let mut leaves = BTreeMap::<_, Vec<_>>::new();
        let mut command_names = HashSet::new();
        for command in commands {
            if HOST_COMMAND_NAMES.contains(&command.name.as_str()) {
                return Err(format!("reserved host command /{}", command.name));
            }
            if RELOAD_NAMES.contains(&command.name.as_str()) {
                return Err(format!("reserved host prefix !{}", command.name));
            }
            command_names.insert(command.name.as_str());
            for alias in &command.prefix_aliases {
                if groups
                    .aliases
                    .insert(alias.clone(), command.name.clone())
                    .is_some()
                {
                    return Err(format!("duplicate prefix alias !{alias}"));
                }
            }
            command.validate_options_order()?;
            if let Some(root) = &command.slash_group {
                if HOST_COMMAND_NAMES.contains(&root.as_str())
                    || RELOAD_NAMES.contains(&root.as_str())
                    || !can_consolidate(command)
                    || command.options.iter().any(|option| is_branch(option.kind))
                {
                    return Err(format!(
                        "command /{} cannot be consolidated under /{root}",
                        command.name
                    ));
                }
                let leaf = command.slash_subcommand.as_ref().unwrap_or(&command.name);
                leaves
                    .entry(root.clone())
                    .or_default()
                    .push((leaf, command));
            } else {
                if command.slash_subcommand.is_some() {
                    return Err(format!(
                        "command /{} has a slash_subcommand without slash_group",
                        command.name
                    ));
                }
                roots.insert(command.name.clone(), command.clone());
            }
        }

        for (root, entries) in leaves {
            let group = roots
                .entry(root.clone())
                .or_insert_with(|| LuaCommandDefinition {
                    name: root.clone(),
                    description: format!("{root} commands"),
                    slash_group: None,
                    slash_subcommand: None,
                    prefix_aliases: Vec::new(),
                    options: Vec::new(),
                    default_member_permissions: None,
                    integration_types: None,
                    contexts: None,
                    nsfw: false,
                    dm_permission: None,
                });
            if !can_consolidate(group)
                || group.default_member_permissions.is_some()
                || group.options.iter().any(|option| !is_branch(option.kind))
            {
                return Err(format!(
                    "slash group /{root} conflicts with an existing command"
                ));
            }
            let mut used: HashSet<_> = group
                .options
                .iter()
                .map(|option| option.name.clone())
                .collect();
            let routes = groups.routes.entry(root.clone()).or_default();
            for (leaf, command) in entries {
                if !used.insert(leaf.clone()) {
                    return Err(format!("duplicate slash route /{root} {leaf}"));
                }
                routes.insert(leaf.clone(), command.name.clone());
                group.options.push(LuaCommandOption {
                    kind: LuaOptionKind::Subcommand,
                    name: leaf.clone(),
                    description: command.description.clone(),
                    required: false,
                    autocomplete: false,
                    choices: Vec::new(),
                    options: command.options.clone(),
                    min_value: None,
                    max_value: None,
                    min_length: None,
                    max_length: None,
                });
            }
            if group.options.len() > 25 {
                return Err(format!("slash group /{root} exceeds Discord's 25 options"));
            }
        }
        for alias in groups.aliases.keys() {
            if command_names.contains(alias.as_str())
                || roots.contains_key(alias)
                || HOST_COMMAND_NAMES.contains(&alias.as_str())
                || RELOAD_NAMES.contains(&alias.as_str())
            {
                return Err(format!(
                    "prefix alias !{alias} collides with a command or slash group"
                ));
            }
        }
        if roots.len() > max {
            return Err(format!(
                "the project defines {} top-level Lua slash commands, exceeding limit of {max}",
                roots.len()
            ));
        }
        groups.definitions = roots.into_values().collect();
        Ok(groups)
    }

    pub fn resolve(&self, root: &str, leaf: &str) -> Option<&str> {
        self.routes.get(root)?.get(leaf).map(String::as_str)
    }

    pub fn prefix_name<'a>(&'a self, root: &'a str) -> &'a str {
        self.aliases.get(root).map_or(root, String::as_str)
    }

    pub fn is_group(&self, root: &str) -> bool {
        self.routes.contains_key(root)
    }
}

fn can_consolidate(command: &LuaCommandDefinition) -> bool {
    !command.nsfw
        && command.resolved_contexts() == [LuaInteractionContext::Guild]
        && command.resolved_integration_types() == [LuaInstallationContext::Guild]
}

pub(super) fn is_branch(kind: LuaOptionKind) -> bool {
    matches!(
        kind,
        LuaOptionKind::Subcommand | LuaOptionKind::SubcommandGroup
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn command(name: &str, group: &str, leaf: &str) -> LuaCommandDefinition {
        serde_json::from_value(json!({
            "name": name, "description": "Test command",
            "slash_group": group, "slash_subcommand": leaf,
        }))
        .unwrap()
    }

    #[test]
    fn synthetic_143_command_inventory_fits_with_grouped_registration() {
        let commands: Vec<_> = (0..143)
            .map(|i| {
                command(
                    &format!("legacy-{i}"),
                    &format!("group-{}", i / 25),
                    &format!("leaf-{i}"),
                )
            })
            .collect();
        let groups = CommandGroups::build(commands.iter(), 95).unwrap();
        assert_eq!(groups.definitions.len(), 6);
        assert_eq!(groups.resolve("group-5", "leaf-142"), Some("legacy-142"));
        assert_eq!(groups.resolve("group-0", "leaf-142"), None);
    }

    #[tokio::test]
    async fn slash_and_legacy_prefix_routes_execute_the_same_lua_handler() {
        use crate::lua::{LuaAction, LuaEngine, LuaExecutionContext, LuaLimits};

        let directory = tempfile::tempdir().unwrap();
        std::fs::write(
            directory.path().join("voice.lua"),
            r#"
          return {
            manifest = {
              id = "tempvoice", name = "Voice", description = "Voice", version = "1.0.0",
              category = "voice", commands = {{
                name = "voiceinterface", description = "Open voice panel",
                slash_group = "voice", slash_subcommand = "panel", prefix_aliases = {"vpanel"},
                options = {{name = "room", type = "string", description = "Room name"}}
              }}
            },
            on_command = function(name, ctx)
              return {{ type = "reply", content = name .. ":" .. ctx.options.room }}
            end
          }
        "#,
        )
        .unwrap();
        let engine = LuaEngine::load(
            directory.path(),
            LuaLimits {
                memory_bytes: 4 * 1024 * 1024,
                instruction_limit: 100_000,
                hook_granularity: 1000,
            },
        )
        .unwrap();
        let registered = engine.slash_command_definitions().await;
        assert_eq!(registered.len(), 1);
        assert_eq!(registered[0].name, "voice");
        assert_eq!(registered[0].options[0].name, "panel");
        assert!(
            engine
                .command_route("voiceinterface", None, false)
                .await
                .is_none()
        );
        for (root, subcommand, prefix) in [
            ("voice", Some("panel"), false),
            ("voice", Some("panel"), true),
            ("voiceinterface", None, true),
            ("vpanel", None, true),
        ] {
            let route = engine
                .command_route(root, subcommand, prefix)
                .await
                .unwrap();
            assert_eq!(route.module_id(), "tempvoice");
            assert_eq!(route.definition().name, "voiceinterface");
            let input = LuaExecutionContext {
                guild_id: Some("42".to_owned()),
                channel_id: "43".to_owned(),
                user_id: "44".to_owned(),
                user_name: "test".to_owned(),
                member_roles: Vec::new(),
                member_permissions: "0".to_owned(),
                locale: "en".to_owned(),
                options: json!({"room":"test"}),
                config: json!({}),
            };
            let actions = engine.execute_routed_command(&route, input).await.unwrap();
            assert!(
                matches!(actions.as_slice(), [LuaAction::Reply { content, .. }] if content == "voiceinterface:test")
            );
        }
    }

    #[test]
    fn rejects_collisions_and_reserved_groups() {
        let a = command("old-a", "voice", "edit");
        let b = command("old-b", "voice", "edit");
        assert!(CommandGroups::build([&a, &b].into_iter(), 95).is_err());
        let reserved = command("old-a", "policy", "edit");
        assert!(CommandGroups::build([&reserved].into_iter(), 95).is_err());
        assert!(CommandGroups::build([&a].into_iter(), 0).is_err());
    }
}
