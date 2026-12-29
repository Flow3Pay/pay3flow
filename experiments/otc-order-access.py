"""Use PG* for an isolated database and psycopg >=3.2. Roll back all fixtures."""
import re
from pathlib import Path
from uuid import uuid4

import psycopg

root = Path(__file__).resolve().parents[1] / "swap"
files = re.findall(r'migrations/(otc.*?\.sql)', (root / "crates/runtime/src/db/mod.rs").read_text())
repo = root.parent / "otc/src/otc/repo"
offers = (repo / "public_offers.rs").read_text()
funding = (repo / "funding.rs").read_text()
mine = re.search(r'const OFFERS_BY_ACTOR: &str =\s*"([^"]+)"', offers)[1]
cancel = re.search(r'const CANCEL_OFFER: &str =\s*"([^"]+)"', offers)[1]
view = re.search(r'fn view\(.*?query_opt\("([^"]+)"', funding, re.S)[1]

with psycopg.connect(cursor_factory=psycopg.RawCursor) as db:
    schema = "test_" + uuid4().hex
    db.execute(f"CREATE SCHEMA {schema}; SET search_path TO {schema}")

    def migrate(legacy=False):
        for file in files:
            sql = (root / "migrations" / file).read_text()
            if legacy and file == "otc_offer_funding.sql":
                sql = sql.split("CREATE INDEX IF NOT EXISTS otc_guest_deposit_sender")[0]
            db.execute(sql)

    def deposit(actor, chain, sender, state="verified"):
        oid = uuid4()
        db.execute("""INSERT INTO otc_offer_funding
            (id,actor,owner_ever,idempotency_key,request,terms,route)
            VALUES ($1,$2,'payout',$3,'{}','{}','{}')""", (oid, actor, oid.hex))
        db.execute("""INSERT INTO otc_p2p_attempts
            (id,funding_id,kind,payer_actor,chain,state,instructions,evidence,idempotency_key)
            VALUES ($1,$1,'payment',$2,$3,$4,'{}',
                jsonb_build_object('leg',jsonb_build_object('sender',$5::text)), $6)""",
                   (oid, actor, chain, state, sender, oid.hex))
        db.execute("""INSERT INTO otc_public_offers (id,actor,seller_ever,body,idempotency_key)
            VALUES ($1,$2,'payout','{}',$3)""", (oid, actor, oid.hex))
        return oid

    migrate(legacy=True)
    order = deposit("guest:lost", "ethereum", "sender")
    other = deposit("guest:lost", "ethereum", "different")
    deposit("guest:lost", "base", "sender")
    deposit("guest:lost", "ethereum", "sender", "confirming")
    deposit("other-account", "ethereum", "sender")
    db.execute("""INSERT INTO otc_login_wallets(chain,address,actor)
        VALUES ('ethereum','payout','recipient'),('ethereum','sender','owner')""")
    # Before multichain login, only the short-lived transfer proof may remain.
    old = deposit("guest:old", "ton", "0:old")
    deposit("guest:old", "solana", "CaseSensitive")
    deposit("guest:old", "solana", "casesensitive")
    deposit("guest:old", "near", "ambiguous.near")
    db.execute("""INSERT INTO otc_login_wallets VALUES ('everscale','0:ever','legacy',now())""")
    db.execute("""INSERT INTO otc_wallets(actor,chain,address,verified_at) VALUES
        ('legacy','ton','0:old',now()-interval '30 days'),
        ('legacy','solana','CaseSensitive',now()-interval '30 days'),
        ('legacy','near','ambiguous.near',now()),
        ('other','near','ambiguous.near',now())""")
    migrate()
    migrate()
    assert set(db.execute("SELECT chain,address FROM otc_login_wallets WHERE actor='legacy'")) == {
        ("everscale", "0:ever"), ("ton", "0:old"), ("solana", "CaseSensitive")}
    assert not db.execute("SELECT 1 FROM otc_login_wallets WHERE chain='near'").fetchall()
    assert len(db.execute(mine, ("legacy",)).fetchall()) == 2
    assert db.execute(view, ("legacy", old)).fetchone()[0]["state"] == "open"
    assert db.execute(cancel, (old, "legacy")).fetchone()[0] == old
    for stranger in ("other", "recipient"):
        assert not db.execute(mine, (stranger,)).fetchall()
        assert not db.execute(view, (stranger, order)).fetchall()
        assert not db.execute(cancel, (order, stranger)).fetchall()
    assert [row[0] for row in db.execute(mine, ("owner",))] == [order]
    assert db.execute(view, ("owner", order)).fetchone()[0]["state"] == "open"
    assert not db.execute(cancel, (other, "owner")).fetchall()
    assert db.execute(cancel, (order, "owner")).fetchone()[0] == order
    assert not db.execute(cancel, (order, "guest:lost")).fetchall()
    assert db.execute(view, ("owner", order)).fetchone()[0]["state"] == "refunding"
    assert db.execute(mine, ("owner",)).fetchone()[4] == "cancelled"
    assert len(db.execute(mine, ("guest:lost",)).fetchall()) == 4
    db.execute("""INSERT INTO otc_public_offers
        (id,actor,seller_ever,body,idempotency_key,state,created_at)
        SELECT md5(i::text)::uuid,'owner','address','{}',i::text,'cancelled',
               now() + interval '1 minute' FROM generate_series(1,101) i""")
    history = db.execute(mine, ("owner",)).fetchall()
    assert len(history) == 102 and history[-1][0] == order
    db.rollback()
    print("OTC upgrade, restart, deposit isolation, status, cancellation and history passed.")
