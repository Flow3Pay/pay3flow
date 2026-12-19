"""Check 1Click delivery of exactly 1 USDT on TON without creating a deposit."""
import json
from datetime import datetime, timedelta, timezone
from urllib.error import HTTPError
from urllib.request import Request, urlopen

HEADERS = {"User-Agent": "Pay3Flow-NEAR-Intents/0.1"}
API = "https://1click.chaindefuser.com/v0"
SOL = "nep141:sol-c800a4bd850783ccb82c2b2c7e84175443606352.omft.near"
TON = "nep245:v2_1.omni.hot.tg:1117_3tsdfyziyc7EJbP2aULWSKU4toBaAcN4FdTgfm5W1mC4ouR"


def check_delivery():
    with urlopen(Request(f"{API}/tokens", headers=HEADERS), timeout=20) as response:
        tokens = json.load(response)
    for chain, asset in (("sol", SOL), ("ton", TON)):
        matches = [t for t in tokens if t["assetId"] == asset]
        if matches and any(
            (t["blockchain"], t["symbol"], t["decimals"]) != (chain, "USDT", 6)
            for t in matches
        ):
            raise SystemExit(f"Unexpected token metadata for {asset}")
        print(chain, asset, "listed" if matches else "absent")

    # Public preview addresses only. An INTENTS recipient would skip TON delivery.
    payload = {
        "dry": True,
        "swapType": "EXACT_OUTPUT",
        "originAsset": SOL,
        "destinationAsset": TON,
        "amount": "1000000",
        "slippageTolerance": 100,
        "depositType": "ORIGIN_CHAIN",
        "refundType": "ORIGIN_CHAIN",
        "refundTo": "So11111111111111111111111111111111111111112",
        "recipientType": "DESTINATION_CHAIN",
        "recipient": "EQCDM_QGggZ3qMa_f3lRPk4_qLDnLTqdi6OkMAV2NB9r5TG3",
        "deadline": (datetime.now(timezone.utc) + timedelta(minutes=3)).isoformat(),
        "quoteWaitingTimeMs": 1000,
    }
    request = Request(
        f"{API}/quote", json.dumps(payload).encode(), {**HEADERS, "Content-Type": "application/json"}
    )
    try:
        with urlopen(request, timeout=20) as response:
            quote = json.load(response)["quote"]
    except HTTPError as error:
        print(f"HTTP {error.code}", error.read(1024).decode(errors="replace"))
        raise SystemExit(1) from None
    if quote["amountOut"] != payload["amount"] or int(quote["amountIn"]) <= 0:
        raise SystemExit("Unexpected exact-output quote")
    print("Dry quote in atomic units", quote["amountIn"], "->", quote["amountOut"])


if __name__ == "__main__":
    check_delivery()
