use serde::{Deserialize, Serialize};

use super::model::validate_snowflake;
use crate::integrations::providers::gaming_hub::{MemberLinkProvider, WatchDirection};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum NoctisCatalogOperation {
    Help { selection: Option<String> },
    Scripts,
}

impl NoctisCatalogOperation {
    pub(super) fn validate(&self) -> Result<(), String> {
        if let Self::Help {
            selection: Some(value),
        } = self
        {
            valid_text(value, 64)?;
            if value.chars().any(char::is_control) {
                return Err("invalid catalog selection".to_owned());
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum PoeOperation {
    Price {
        item: Option<String>,
        league: Option<String>,
    },
    Trend {
        item: String,
        league: Option<String>,
    },
    League {
        league: Option<String>,
    },
    PlannerList,
    WatchList,
    WatchSet {
        league: String,
        item: String,
        direction: WatchDirection,
        threshold: f64,
    },
    WatchRemove {
        league: String,
        item: String,
    },
}

impl PoeOperation {
    pub(crate) fn policy_key(&self) -> &'static str {
        match self {
            Self::WatchList | Self::WatchSet { .. } | Self::WatchRemove { .. } => "poe_watch",
            _ => "poe_read",
        }
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        let (item, league) = match self {
            Self::Price { item, league } => (item.as_deref(), league.as_deref()),
            Self::Trend { item, league } => (Some(item.as_str()), league.as_deref()),
            Self::League { league } => (None, league.as_deref()),
            Self::PlannerList | Self::WatchList => (None, None),
            Self::WatchSet {
                league,
                item,
                threshold,
                ..
            } => {
                if !threshold.is_finite() || *threshold <= 0.0 {
                    return Err("Invalid Chaos threshold".to_owned());
                }
                (Some(item.as_str()), Some(league.as_str()))
            }
            Self::WatchRemove { league, item } => (Some(item.as_str()), Some(league.as_str())),
        };
        for text in [item, league].into_iter().flatten() {
            valid_text(text, 120)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum MemberLinksOperation {
    List,
    Set {
        provider: MemberLinkProvider,
        value: String,
    },
    Remove {
        provider: MemberLinkProvider,
    },
}

impl MemberLinksOperation {
    pub(super) fn validate(&self) -> Result<(), String> {
        if let Self::Set { provider, value } = self {
            provider.profile(value).map_err(str::to_owned)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum TempVoiceOperation {
    Create {
        name: String,
        category_id: Option<String>,
        user_limit: Option<u8>,
    },
    Edit {
        channel_id: String,
        name: Option<String>,
        user_limit: Option<u8>,
    },
    EditOwned {
        name: Option<String>,
        user_limit: Option<u8>,
    },
    Delete {
        channel_id: String,
    },
    Move {
        user_id: String,
        channel_id: String,
    },
    Disconnect {
        user_id: String,
    },
    Overwrite {
        channel_id: String,
        target: VoiceOverwriteTarget,
        allow: String,
        deny: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum VoiceOverwriteTarget {
    Role { id: String },
    Member { id: String },
}

pub(crate) const VOICE_OVERWRITE_BITS: serenity::all::Permissions = {
    use serenity::all::Permissions as P;
    P::from_bits_retain(
        P::VIEW_CHANNEL.bits()
            | P::CONNECT.bits()
            | P::SPEAK.bits()
            | P::STREAM.bits()
            | P::USE_VAD.bits(),
    )
};

impl TempVoiceOperation {
    pub(super) fn validate(&self) -> Result<(), String> {
        match self {
            Self::Create {
                name,
                category_id,
                user_limit,
            } => {
                valid_text(name, 100)?;
                if let Some(id) = category_id {
                    validate_snowflake(id)?;
                }
                validate_user_limit(*user_limit)
            }
            Self::Edit {
                channel_id,
                name,
                user_limit,
            } => {
                validate_snowflake(channel_id)?;
                validate_voice_edit(name.as_deref(), *user_limit)
            }
            Self::EditOwned { name, user_limit } => {
                validate_voice_edit(name.as_deref(), *user_limit)
            }
            Self::Delete { channel_id } => validate_snowflake(channel_id),
            Self::Move {
                user_id,
                channel_id,
            } => {
                validate_snowflake(user_id)?;
                validate_snowflake(channel_id)
            }
            Self::Disconnect { user_id } => validate_snowflake(user_id),
            Self::Overwrite {
                channel_id,
                target,
                allow,
                deny,
            } => {
                validate_snowflake(channel_id)?;
                let (VoiceOverwriteTarget::Role { id } | VoiceOverwriteTarget::Member { id }) =
                    target;
                validate_snowflake(id)?;
                let allow = voice_overwrite_permissions(allow)?;
                let deny = voice_overwrite_permissions(deny)?;
                if allow.intersects(deny) {
                    return Err("voice overwrite allow and deny overlap".to_owned());
                }
                Ok(())
            }
        }
    }
}

fn validate_voice_edit(name: Option<&str>, user_limit: Option<u8>) -> Result<(), String> {
    if let Some(name) = name {
        valid_text(name, 100)?;
        if name.chars().any(char::is_control) {
            return Err("voice name contains a control character".to_owned());
        }
    }
    if name.is_none() && user_limit.is_none() {
        return Err("voice edit requires a name or user limit".to_owned());
    }
    validate_user_limit(user_limit)
}

fn validate_user_limit(limit: Option<u8>) -> Result<(), String> {
    if limit.is_some_and(|limit| limit > 99) {
        return Err("voice user limit cannot exceed 99".to_owned());
    }
    Ok(())
}

pub(crate) fn voice_overwrite_permissions(
    value: &str,
) -> Result<serenity::all::Permissions, String> {
    let bits = value
        .parse::<u64>()
        .map_err(|_| "invalid voice overwrite permission bits")?;
    let permissions = serenity::all::Permissions::from_bits_retain(bits);
    if !VOICE_OVERWRITE_BITS.contains(permissions) {
        return Err("voice overwrites may only affect voice access permissions".to_owned());
    }
    Ok(permissions)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogCategory {
    Member,
    Voice,
    Role,
    Message,
    Server,
}

impl LogCategory {
    pub(crate) const fn key(self) -> &'static str {
        match self {
            Self::Member => "member",
            Self::Voice => "voice",
            Self::Role => "role",
            Self::Message => "message",
            Self::Server => "server",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogEmbed {
    pub title: String,
    pub description: Option<String>,
    pub color: Option<u32>,
    #[serde(default)]
    pub fields: Vec<LogField>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogField {
    pub name: String,
    pub value: String,
    #[serde(default)]
    pub inline: bool,
}

impl LogEmbed {
    pub(super) fn validate(&self, categories: &[LogCategory]) -> Result<(), String> {
        let distinct: std::collections::HashSet<_> = categories.iter().collect();
        if categories.is_empty() || categories.len() > 5 || distinct.len() != categories.len() {
            return Err("log embed requires up to five distinct destinations".to_owned());
        }
        valid_text(&self.title, 256)?;
        if let Some(description) = &self.description {
            valid_text(description, 4096)?;
        }
        if self.fields.len() > 25 || self.color.is_some_and(|color| color > 0xFF_FF_FF) {
            return Err("invalid log embed fields or color".to_owned());
        }
        for field in &self.fields {
            valid_text(&field.name, 256)?;
            valid_text(&field.value, 1024)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum ModmailOperation {
    Setup { staff_channel_id: String },
    Open { content: String },
    Relay { thread_id: String, content: String },
    Reply { content: String },
    Close,
}

impl ModmailOperation {
    pub(super) fn validate(&self) -> Result<(), String> {
        match self {
            Self::Setup { staff_channel_id } => validate_snowflake(staff_channel_id),
            Self::Open { content } | Self::Reply { content } => valid_text(content, 1500),
            Self::Relay { thread_id, content } => {
                validate_snowflake(thread_id)?;
                valid_text(content, 1500)
            }
            Self::Close => Ok(()),
        }
    }
}

pub(crate) const MAX_CARD_SVG_BYTES: usize = 32 * 1024;

pub(crate) fn validate_svg(svg: &str) -> Result<(), String> {
    if svg.trim().is_empty() || svg.len() > MAX_CARD_SVG_BYTES {
        return Err(format!(
            "card SVG must contain 1 to {MAX_CARD_SVG_BYTES} bytes"
        ));
    }
    Ok(())
}

pub(crate) fn escape_mentions(value: &str) -> String {
    value.replace('@', "@\u{200B}")
}

fn valid_text(value: &str, max: usize) -> Result<(), String> {
    if value.trim().is_empty() || value.chars().count() > max || value.contains('\0') {
        return Err(format!("text must contain 1 to {max} characters"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::lua::LuaAction;
    use serde_json::json;

    #[test]
    fn new_actions_validate_typed_payloads() {
        for value in [
            json!({"type":"temp_voice","operation":{"op":"create","name":"Room","user_limit":99}}),
            json!({"type":"temp_voice","operation":{"op":"edit","channel_id":"42","name":"Room"}}),
            json!({"type":"temp_voice","operation":{"op":"delete","channel_id":"42"}}),
            json!({"type":"temp_voice","operation":{"op":"move","channel_id":"42","user_id":"43"}}),
            json!({"type":"temp_voice","operation":{"op":"disconnect","user_id":"43"}}),
            json!({"type":"temp_voice","operation":{"op":"overwrite","channel_id":"42","target":{"kind":"role","id":"43"},"allow":"1024","deny":"0"}}),
            json!({"type":"log_embed","categories":["member","role"],"embed":{"title":"Update"}}),
            json!({"type":"modmail","operation":{"op":"open","content":"Hello"}}),
            json!({"type":"modmail","operation":{"op":"relay","thread_id":"42","content":"Hello"}}),
            json!({"type":"modmail","operation":{"op":"reply","content":"Hello"}}),
            json!({"type":"modmail","operation":{"op":"close"}}),
            json!({"type":"render_card","svg":"<svg/>"}),
        ] {
            let action: LuaAction = serde_json::from_value(value).unwrap();
            assert!(action.validate().is_ok(), "{action:?}");
        }
        for value in [
            json!({"type":"temp_voice","operation":{"op":"create","name":"Room","user_limit":100}}),
            json!({"type":"temp_voice","operation":{"op":"edit","channel_id":"0"}}),
            json!({"type":"temp_voice","operation":{"op":"overwrite","channel_id":"42","target":{"kind":"role","id":"43"},"allow":"8","deny":"0"}}),
            json!({"type":"temp_voice","operation":{"op":"overwrite","channel_id":"42","target":{"kind":"role","id":"43"},"allow":"1024","deny":"1024"}}),
            json!({"type":"log_embed","categories":["server","server"],"embed":{"title":"Update"}}),
            json!({"type":"modmail","operation":{"op":"relay","thread_id":"0","content":"Hello"}}),
            json!({"type":"render_card","svg":" "}),
        ] {
            let action: LuaAction = serde_json::from_value(value).unwrap();
            assert!(action.validate().is_err(), "{action:?}");
        }
    }
}
