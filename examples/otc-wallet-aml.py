"""Check all wallet networks on a local OTC backend with FlowAML running."""
import json
import os
import time
from urllib.request import Request, urlopen

URL = os.environ.get("OTC_URL", "http://127.0.0.1:8080").rstrip("/") + "/api/otc/wallet/aml"
EVM = (
    "ethereum", "optimism", "bnb-smart-chain", "gnosis", "polygon-pos",
    "avalanche-c", "arbitrum-one", "base", "sei", "linea", "plasma", "ink",
)
WALLETS = {
    **dict.fromkeys(EVM, "0x" + "AB" * 20),
    "everscale": "0:" + "AB" * 32,
    "ton": "EQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAM9c",
    "near": "Alice.Near",
    "solana": "So11111111111111111111111111111111111111112",
    "tron": "T9yD14Nj9j7xAB4dbGeiX9h8unkKHxuWwb",
    "sui": "0x" + "AB" * 32,
    "aptos": "0xA",
}


def lookup(network, address):
    body = json.dumps({"network": network, "address": address}).encode()
    request = Request(URL, data=body, headers={"Content-Type": "application/json"})
    with urlopen(request, timeout=10) as response:
        result = json.load(response)
    if result["network"] != network or result["aml_score"] not in range(11):
        raise ValueError(result)
    return result


def main():
    pending = WALLETS.copy()
    for attempt in range(12):
        if attempt:
            time.sleep(2)
        for network, address in list(pending.items()):
            result = lookup(network, address)
            if result["aml_score"] == 0:
                continue
            if lookup(network, result["address"]) != result:
                raise ValueError(f"{network} score changed on reconnect")
            print(network, f"{result['aml_score']}/10")
            del pending[network]
        if not pending:
            return
    raise SystemExit("Still awaiting assessment on " + ", ".join(pending))


if __name__ == "__main__":
    main()
