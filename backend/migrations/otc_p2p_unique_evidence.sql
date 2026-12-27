-- Solana transactions can batch transfers. The receipt already records the
-- exact SPL transfer verified for this attempt.
ALTER TABLE otc_p2p_attempts ADD COLUMN IF NOT EXISTS solana_sighting_expires_height BIGINT;
ALTER TABLE otc_p2p_attempts ADD COLUMN IF NOT EXISTS reference_discovered BOOLEAN NOT NULL DEFAULT FALSE;
ALTER TABLE otc_p2p_attempts ADD COLUMN IF NOT EXISTS solana_broadcast_reference TEXT;
ALTER TABLE otc_p2p_attempts ADD COLUMN IF NOT EXISTS solana_broadcast_expiry_height BIGINT;

CREATE UNIQUE INDEX IF NOT EXISTS otc_solana_evidence_once
    ON otc_p2p_attempts (
        (COALESCE(evidence->>'identity', reference)),
        (evidence #>> '{raw,transfer,sender}'),
        (evidence #>> '{raw,transfer,destination}'),
        (evidence #>> '{raw,transfer,mint}'),
        (evidence #>> '{raw,transfer,amount}')
    )
    WHERE chain='solana' AND state='verified';

-- The canonical receiving message identifies an EVER transfer regardless of
-- which transaction hash the wallet supplied.
ALTER TABLE otc_p2p_attempts ADD COLUMN IF NOT EXISTS ever_receipt_historical_duplicate BOOLEAN NOT NULL DEFAULT FALSE;

DO $$ BEGIN
    IF to_regclass('otc_ever_evidence_once') IS NULL THEN
        -- Preserve the recorded history and reserve each used receipt once.
        -- Ordering selects an index entry, not the rightful recipient.
        WITH ranked AS (
            SELECT id, row_number() OVER (
                PARTITION BY evidence->>'identity' ORDER BY updated_at, id
            ) AS receipt_rank
            FROM otc_p2p_attempts
            WHERE chain='everscale' AND state='verified' AND evidence->>'identity' IS NOT NULL
        )
        UPDATE otc_p2p_attempts a SET ever_receipt_historical_duplicate=TRUE
        FROM ranked r WHERE a.id=r.id AND r.receipt_rank>1;
    END IF;
END $$;

CREATE UNIQUE INDEX IF NOT EXISTS otc_ever_evidence_once
    ON otc_p2p_attempts ((evidence->>'identity'))
    WHERE chain='everscale' AND state='verified' AND evidence->>'identity' IS NOT NULL
          AND NOT ever_receipt_historical_duplicate;
