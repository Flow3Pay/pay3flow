-- otc_p2p_ui creates avatars after the custody migration. Reuse its exact
-- allowlist on upgrades and fresh installs without rescanning tables on restart.
DO $$
DECLARE
    wallet_check text;
    target text;
    check_name text;
BEGIN
    SELECT pg_get_constraintdef(oid) INTO STRICT wallet_check FROM pg_constraint
    WHERE conrelid = 'otc_wallet_challenges'::regclass
      AND conname = 'otc_wallet_challenges_chain_check';

    FOREACH target IN ARRAY ARRAY['otc_avatars', 'otc_inventory', 'otc_login_challenges'] LOOP
        check_name := target || '_chain_check';
        IF NOT EXISTS (
            SELECT FROM pg_constraint
            WHERE conrelid = target::regclass AND conname = check_name
              AND pg_get_constraintdef(oid) = wallet_check
        ) THEN
            EXECUTE format('ALTER TABLE %I DROP CONSTRAINT IF EXISTS %I, ADD CONSTRAINT %I %s',
                           target, check_name, check_name, wallet_check);
        END IF;
    END LOOP;
END $$;
