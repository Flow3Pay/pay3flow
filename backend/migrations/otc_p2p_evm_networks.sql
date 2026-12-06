-- Peer-to-peer attempts store the network the handoff was built for, including
-- direct non-EVM contours (Solana, TON, NEAR). Do not constrain this column to
-- a fixed list: new supported networks must not require a schema migration.
ALTER TABLE otc_p2p_attempts
 DROP CONSTRAINT IF EXISTS otc_p2p_attempts_chain_check;
