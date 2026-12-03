use super::{Dataset, Kind::*};

pub(super) const DATASETS: &[Dataset] = &[
    Dataset {
        source: "cms_site_settings",
        target: "cms_site_settings",
        query: "SELECT CAST(guild_id AS CHAR) AS guild_id,
                  CASE WHEN JSON_VALID(social_links_json) AND JSON_VALID(theme_json)
                        AND JSON_TYPE(social_links_json) = 'ARRAY' AND JSON_TYPE(theme_json) = 'OBJECT'
                        AND CHAR_LENGTH(COALESCE(portal_subtitle, '')) <= 200
                   THEN JSON_OBJECT(
                       'brand_name', brand_name,
                       'brand_label', brand_label,
                       'portal_title', portal_title,
                       'portal_subtitle', portal_subtitle,
                       'public_badge', public_badge,
                       'member_badge', member_badge,
                       'admin_badge', admin_badge,
                       'login_label', login_label,
                       'nav_portal_label', nav_portal_label,
                       'nav_games_label', nav_games_label,
                       'nav_guides_label', nav_guides_label,
                       'nav_tierlists_label', nav_tierlists_label,
                       'nav_builds_label', nav_builds_label,
                       'nav_ranking_label', nav_ranking_label,
                       'nav_helpers_label', nav_helpers_label,
                       'nav_tools_label', nav_tools_label,
                       'nav_craft_label', nav_craft_label,
                       'nav_member_label', nav_member_label,
                       'nav_cms_label', nav_cms_label,
                       'nav_operations_label', nav_operations_label,
                       'game_switcher_label', game_switcher_label,
                       'empty_title', empty_title,
                       'empty_text', empty_text,
                       'empty_post_feed_text', empty_post_feed_text,
                       'empty_event_feed_text', empty_event_feed_text,
                       'logo_url', logo_url,
                       'favicon_url', favicon_url,
                       'social_links', JSON_EXTRACT(social_links_json, '$'),
                       'theme', JSON_EXTRACT(theme_json, '$')
                   ) END AS branding,
                   CAST(updated_by AS CHAR) AS updated_by_user_id, CAST(updated_at AS CHAR) AS updated_at
                FROM cms_site_settings ORDER BY guild_id LIMIT ? OFFSET ?",
        keys: &["guild_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("branding", JsonObject),
            ("updated_by_user_id", OptionalSnowflake),
            ("updated_at", Timestamp),
        ],
    },
    Dataset {
        source: "cms_taxonomies",
        target: "cms_taxonomies",
        query: "SELECT CAST(guild_id AS CHAR) AS guild_id, CAST(id AS CHAR) AS legacy_id,
                       taxonomy_type AS kind, slug, name AS label,
                       CAST(parent_id AS CHAR) AS parent_id, description, color,
                       CAST(sort_order AS CHAR) AS sort_order
                FROM cms_taxonomies ORDER BY guild_id, id LIMIT ? OFFSET ?",
        keys: &["guild_id", "legacy_id"],
        fields: &[
            ("guild_id", Snowflake),
            ("legacy_id", Bigint),
            ("kind", Text),
            ("slug", Text),
            ("label", Text),
            ("parent_id", OptionalBigint),
            ("description", OptionalText),
            ("color", OptionalText),
            ("sort_order", SignedInt),
        ],
    },
];
