-- A funding request is private. Only a final deposit creates a public offer
-- with the same UUID. The original attempt and key material follow the funds.
CREATE TABLE IF NOT EXISTS otc_offer_funding (
 id UUID PRIMARY KEY,
 actor TEXT NOT NULL,
 owner_ever TEXT NOT NULL,
 idempotency_key TEXT NOT NULL,
 request JSONB NOT NULL,
 terms JSONB NOT NULL,
 route JSONB NOT NULL,
 target_id UUID REFERENCES otc_public_offers(id),
 created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
 expires_at TIMESTAMPTZ NOT NULL DEFAULT now() + interval '24 hours',
 UNIQUE(actor,idempotency_key)
);
ALTER TABLE otc_temp_wallets ADD COLUMN IF NOT EXISTS funding_id UUID REFERENCES otc_offer_funding(id);
CREATE UNIQUE INDEX IF NOT EXISTS otc_funding_wallet_role ON otc_temp_wallets(funding_id,role)
 WHERE funding_id IS NOT NULL AND trade_id IS NULL;
ALTER TABLE otc_p2p_attempts ADD COLUMN IF NOT EXISTS funding_id UUID REFERENCES otc_offer_funding(id);
ALTER TABLE otc_p2p_attempts ALTER COLUMN trade_id DROP NOT NULL;
ALTER TABLE otc_p2p_attempts DROP CONSTRAINT IF EXISTS otc_attempt_parent;
ALTER TABLE otc_p2p_attempts ADD CONSTRAINT otc_attempt_parent CHECK(trade_id IS NOT NULL OR funding_id IS NOT NULL);
CREATE UNIQUE INDEX IF NOT EXISTS otc_funding_attempt ON otc_p2p_attempts(funding_id) WHERE funding_id IS NOT NULL;
ALTER TABLE otc_p2p_trades ADD COLUMN IF NOT EXISTS mirror_offer_id UUID REFERENCES otc_public_offers(id);
CREATE UNIQUE INDEX IF NOT EXISTS otc_one_mirror ON otc_p2p_trades(mirror_offer_id) WHERE mirror_offer_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS otc_mirror_lookup ON otc_public_offers(
 (body->>'ever_units'), (body->>'usdt_units'), (body->>'stablecoin'), created_at, id
) WHERE state='open';

-- A guest can fund several orders from different wallets. Recover only the
-- individual finalized deposit, never the guest actor or a payout address.
CREATE INDEX IF NOT EXISTS otc_guest_deposit_sender ON otc_p2p_attempts
 (chain, (evidence #>> '{leg,sender}'))
 WHERE funding_id IS NOT NULL AND state='verified' AND payer_actor LIKE 'guest:%';
CREATE OR REPLACE VIEW otc_guest_order_access AS
 SELECT a.funding_id AS id, w.actor
 FROM otc_p2p_attempts a
 JOIN otc_login_wallets w ON w.chain=a.chain AND w.address=a.evidence #>> '{leg,sender}'
 WHERE a.funding_id IS NOT NULL AND a.state='verified' AND a.payer_actor LIKE 'guest:%';

-- An unmatched bid refunds from the vault without any local wallet.
ALTER TABLE otc_temp_settlements ALTER COLUMN wallet_id DROP NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS otc_vault_deposit_once
 ON otc_offer_funding ((route->>'vault_contract'), (route->>'vault_order'))
 WHERE route ? 'vault_order';
