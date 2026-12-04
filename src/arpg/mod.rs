pub(crate) mod news;
pub(crate) mod steam;

use sha2::{Digest, Sha256};

/// Preserve the Noctis item identity for imported SHA-256 deduplication keys.
pub fn network_item_key(source_type: &str, external_id: &str, canonical_url: &str) -> [u8; 32] {
    let identity = if external_id.is_empty() {
        canonical_url
    } else {
        external_id
    };
    let mut hash = Sha256::new();
    hash.update(source_type);
    hash.update(b"\n");
    hash.update(identity);
    hash.finalize().into()
}

/// A newly imported or uninitialized feed must establish a baseline before publishing.
pub fn should_publish_news(
    watermark: Option<jiff::Timestamp>,
    published_at: jiff::Timestamp,
    observed_at: jiff::Timestamp,
) -> bool {
    watermark.is_some_and(|watermark| {
        published_at > watermark
            && published_at <= observed_at
            && observed_at.duration_since(published_at).as_secs() <= 48 * 60 * 60
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reuses_legacy_keys_with_url_fallback() {
        let key = network_item_key("steam_news", "123", "https://example.com/old");
        assert_eq!(
            hex::encode(key),
            "69d0c7c188f7f5472534b1cf7c0d8a1a3557fc5bbad14230d0859bf4923e33d9"
        );
        assert_eq!(
            key,
            network_item_key("steam_news", "123", "https://example.com/new")
        );
        assert_ne!(
            network_item_key("steam_news", "", "https://example.com/old"),
            network_item_key("steam_news", "", "https://example.com/new")
        );
    }

    #[test]
    fn ignores_baselines_replays_expired_news_and_future_posts() {
        let observed = "2026-01-15T00:00:00Z".parse().unwrap();
        let watermark = "2026-01-14T00:00:00Z".parse().unwrap();
        let fresh = "2026-01-14T01:00:00Z".parse().unwrap();
        let old = "2026-01-01T00:00:00Z".parse().unwrap();
        let future = "2026-01-16T00:00:00Z".parse().unwrap();
        assert!(!should_publish_news(None, fresh, observed));
        assert!(!should_publish_news(Some(watermark), watermark, observed));
        assert!(!should_publish_news(
            Some(old),
            "2026-01-02T00:00:00Z".parse().unwrap(),
            observed
        ));
        assert!(!should_publish_news(Some(watermark), future, observed));
        assert!(should_publish_news(Some(watermark), fresh, observed));
    }
}
