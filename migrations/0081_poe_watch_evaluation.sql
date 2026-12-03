ALTER TABLE poe_price_watchlist
    ADD COLUMN direction TEXT CHECK (direction IN ('above', 'below')),
    ADD COLUMN enabled BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN matched BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN last_checked_at TIMESTAMPTZ,
    ADD COLUMN triggered_at TIMESTAMPTZ,
    ADD CONSTRAINT poe_price_watchlist_enabled_threshold
        CHECK (NOT enabled OR (direction IS NOT NULL AND threshold IS NOT NULL AND threshold > 0));

CREATE INDEX poe_price_watchlist_active_market_idx
    ON poe_price_watchlist (game, league, item_key) WHERE enabled;
