"""Run with PG* variables pointing to an isolated test database and psycopg 3."""
import re
from pathlib import Path
from uuid import uuid4

import psycopg

root = Path(__file__).resolve().parents[1] / "swap"
files = re.findall(r'migrations/(.*?\.sql)', (root / "crates/runtime/src/db/mod.rs").read_text())
tables = {
    'otc_avatars': "(%s,'address',null,'svg')",
    'otc_inventory': "(%s,0,0,now())",
    'otc_login_challenges': "(gen_random_uuid(),%s,'address','msg',now())",
}
with psycopg.connect() as db:
    db.execute(f'create schema test_{(schema := uuid4().hex)}; set search_path to test_{schema}')
    for phase in ('legacy', 'upgrade', 'restart'):
        for file in files:
            if phase == 'legacy' and file == 'otc_wallet_chain_checks.sql':
                continue
            db.execute((root / 'migrations' / file).read_text())
        for table, values in tables.items():
            insert = f'insert into {table} values {values}'
            rejected = 'solana' if phase == 'legacy' else 'unknown'
            try:
                with db.transaction():
                    db.execute(insert, [rejected])
            except psycopg.errors.CheckViolation as err:
                assert err.diag.constraint_name == table + '_chain_check'
                print(phase, rejected, err.sqlstate, err.diag.constraint_name)
            else:
                raise AssertionError((phase, table, rejected))
            if phase == 'legacy':
                db.execute(insert, ['ethereum'])
            elif phase == 'upgrade':
                for chain in 'everscale gnosis arbitrum-one base polygon-pos avalanche-c bnb-smart-chain optimism sei near tron solana sui ton aptos'.split():
                    db.execute(insert, [chain])
            if phase != 'legacy':
                assert db.execute(f'select count(*) from {table}').fetchone()[0] == 16
    db.rollback()
