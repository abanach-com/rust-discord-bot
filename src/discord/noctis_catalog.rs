use anyhow::Result;
use serenity::all::{GuildId, Permissions};

use crate::{
    AppState,
    lua::{
        LuaInstallationContext, LuaInteractionContext, NoctisCatalogOperation,
        host_actions::escape_mentions,
    },
};

use super::handler::allows_command_permissions;

const PAGE_SIZE: usize = 12;

pub(super) async fn execute(
    state: &AppState,
    guild_id: GuildId,
    permissions: Permissions,
    operation: &NoctisCatalogOperation,
) -> Result<Option<String>> {
    let manifests = state.scripts.manifests().await;
    let ids = manifests
        .iter()
        .map(|module| module.id.clone())
        .collect::<Vec<_>>();
    let settings = state
        .storage
        .get_module_settings_batch(&guild_id.to_string(), &ids)
        .await?;
    let is_enabled = |module_id: &str, default| {
        settings
            .get(module_id)
            .map_or(default, |settings| settings.enabled)
    };

    let (heading, page, entries) = match operation {
        NoctisCatalogOperation::Scripts => (
            "Installed Lua modules",
            1,
            manifests
                .iter()
                .map(|module| {
                    let enabled = is_enabled(&module.id, module.default_enabled);
                    format!(
                        "{} · {}",
                        module.id,
                        if enabled { "enabled" } else { "disabled" }
                    )
                })
                .collect::<Vec<_>>(),
        ),
        NoctisCatalogOperation::Help { selection } => {
            let (page, filter) = parse_selection(selection.as_deref());
            let mut entries = Vec::new();
            for module in &manifests {
                if !is_enabled(&module.id, module.default_enabled)
                    || filter.is_some_and(|filter| !module.id.eq_ignore_ascii_case(filter))
                {
                    continue;
                }
                for command in &module.commands {
                    if !allows_command_permissions(command, permissions)
                        || !command
                            .resolved_contexts()
                            .contains(&LuaInteractionContext::Guild)
                        || !command
                            .resolved_integration_types()
                            .contains(&LuaInstallationContext::Guild)
                    {
                        continue;
                    }
                    let name = match &command.slash_group {
                        Some(root) => {
                            let leaf = command.slash_subcommand.as_deref().unwrap_or(&command.name);
                            format!("/{root} {leaf}")
                        }
                        None => format!("/{}", command.name),
                    };
                    entries.push(format!(
                        "{name} · {}",
                        escape_mentions(&command.description)
                    ));
                }
            }
            entries.sort_unstable();
            ("Available Lua commands", page, entries)
        }
    };
    Ok(Some(format_page(heading, &entries, page, operation)))
}

fn parse_selection(selection: Option<&str>) -> (usize, Option<&str>) {
    match selection.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => match value.parse::<usize>() {
            Ok(page) => (page.max(1), None),
            Err(_) => (1, Some(value)),
        },
        None => (1, None),
    }
}

fn format_page(
    heading: &str,
    entries: &[String],
    page: usize,
    operation: &NoctisCatalogOperation,
) -> String {
    if entries.is_empty() {
        return "No Lua entries match.".to_owned();
    }
    if matches!(operation, NoctisCatalogOperation::Scripts) {
        return format!("{heading}\n{}", entries.join("\n"));
    }

    let total = entries.len().div_ceil(PAGE_SIZE);
    if page > total {
        return format!("{heading}: choose a page from 1 to {total}.");
    }
    let from = (page - 1) * PAGE_SIZE;
    let to = entries.len().min(from + PAGE_SIZE);
    format!(
        "{heading} · {page}/{total}\n{}",
        entries[from..to].join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_accepts_noctis_page_and_module_arguments() {
        let entries = (1..=13)
            .map(|id| format!("/sample-{id}"))
            .collect::<Vec<_>>();
        let operation = NoctisCatalogOperation::Help {
            selection: Some("2".to_owned()),
        };
        let (page, filter) = parse_selection(Some("2"));
        assert_eq!((page, filter), (2, None));
        assert_eq!(
            parse_selection(Some("poe_economy")),
            (1, Some("poe_economy"))
        );
        let rendered = format_page("Catalog", &entries, page, &operation);
        assert!(rendered.contains("2/2"));
        assert!(rendered.contains("/sample-13"));
        assert!(!rendered.contains("/sample-12"));
    }
}
