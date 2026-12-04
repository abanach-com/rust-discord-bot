ALTER TABLE poe_price_watchlist
    ADD COLUMN notification_price DOUBLE PRECISION
        CHECK (notification_price >= 0 AND notification_price < 'Infinity'::DOUBLE PRECISION),
    ADD COLUMN notification_claimed_for TIMESTAMPTZ,
    ADD COLUMN notification_outcome TEXT
        CHECK (notification_outcome IN ('reserved', 'sent', 'unavailable', 'rejected', 'uncertain'));

CREATE INDEX poe_price_watchlist_pending_dm_idx
    ON poe_price_watchlist (triggered_at)
    WHERE enabled AND matched AND notification_price IS NOT NULL
      AND notification_claimed_for IS DISTINCT FROM triggered_at;
