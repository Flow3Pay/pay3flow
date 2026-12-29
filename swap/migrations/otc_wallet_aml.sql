-- One durable assessment per wallet, independent of session and proof expiry.
CREATE TABLE IF NOT EXISTS otc_wallet_aml (
    network TEXT NOT NULL,
    address TEXT NOT NULL,
    score SMALLINT NOT NULL DEFAULT 0 CHECK (score BETWEEN 0 AND 10),
    next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    assessed_at TIMESTAMPTZ,
    PRIMARY KEY (network, address)
);
CREATE INDEX IF NOT EXISTS otc_wallet_aml_pending
    ON otc_wallet_aml (next_attempt_at) WHERE score = 0;

-- Proofs already store canonical addresses except for legacy mixed-case keys
-- and short Aptos addresses. Keep base58 case intact.
INSERT INTO otc_wallet_aml(network, address)
SELECT chain, CASE
    WHEN chain IN ('ethereum', 'everscale') THEN lower(address)
    WHEN chain = 'aptos' THEN '0x' || lpad(substr(address, 3), 64, '0')
    ELSE address END
FROM (
    SELECT chain, address FROM otc_login_wallets
    UNION ALL
    SELECT chain, address FROM otc_wallets
) wallets
ON CONFLICT DO NOTHING;
