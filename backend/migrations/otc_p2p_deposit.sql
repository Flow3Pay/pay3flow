-- The exact authorized transfer is already included in a block but the chain
-- has not finalized it: the recipient (a temporary wallet for custodial deals)
-- already holds the funds. Persisting the first sighting lets the API report
-- "funds arrived, waiting for finality" instead of leaving the client to infer
-- it from a bare `confirming` state.
ALTER TABLE otc_p2p_attempts ADD COLUMN IF NOT EXISTS deposit_seen_at TIMESTAMPTZ;
-- Rotate the limited observer batch independently of business state changes.
ALTER TABLE otc_p2p_attempts ADD COLUMN IF NOT EXISTS last_polled_at TIMESTAMPTZ;
ALTER TABLE otc_p2p_attempts ADD COLUMN IF NOT EXISTS last_checked_at TIMESTAMPTZ;
-- Provider deposit observations are distinct from destination-chain finality.
ALTER TABLE otc_p2p_attempts ADD COLUMN IF NOT EXISTS intents_progress TEXT;
