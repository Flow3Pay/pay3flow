"""Isolated HTTP + PostgreSQL exercise for the TRON → TON route pilot.

Run with --backend pointing to a freshly built pay3flow-b2b binary.
Only loopback services are used as quote, chain-proof, and settlement fixtures.
"""

import argparse
import base64
import concurrent.futures
import hashlib
import hmac
from http.client import HTTPConnection
import json
import os
from pathlib import Path
import secrets
import socket
import statistics
import subprocess
import tempfile
import threading
import time
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.error import HTTPError, URLError
from urllib.parse import parse_qs, urlsplit
from urllib.request import ProxyHandler, Request, build_opener
from uuid import uuid4

TRON = 728126428
TON = 224235520
BASE = 8453
USDT = "TR7NHqjeKQxGTCi8q8ZY4pL8otSzgjLj6t"
USDC = "0x833589fcd6edb6e08f4c7c32d4f71b54bda02913"
GRAM = "EQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAM9c"
TIDEPOOL_BASE_USDC = "nep141:base-0x38d81431b9f76d9699af7517040d5221d9dea252.tp-omft.testnet"
TIDEPOOL_ETH_USDC = "nep141:eth-0x2e6ad9e6d59bb4585ea0e6762c3b637dde29dad2.tp-omft.testnet"
TIDEPOOL_BASE_USDT = "nep141:base-0xc15cf5600225302675604310094f134e88705e62.tp-omft.testnet"
TIDEPOOL_ETH_USDT = "nep141:eth-0x650f12ba31777de8ded47287a8cc86be737646fe.tp-omft.testnet"
TOKENS = [
    dict(assetId="nep141:tron-d28a265909efecdcee7c5028585214ea0b96f015.omft.near",
         blockchain="tron", symbol="USDT", decimals=6, contractAddress=USDT),
    dict(assetId="nep141:base-0x833589fcd6edb6e08f4c7c32d4f71b54bda02913.omft.near",
         blockchain="base", symbol="USDC", decimals=6, contractAddress=USDC),
    dict(assetId="nep245:v2_1.omni.hot.tg:1117_", blockchain="ton", symbol="GRAM", decimals=9),
]
TOKENS.extend(dict(assetId=asset, blockchain=chain, symbol=symbol, decimals=6)
              for asset, chain, symbol in [(TIDEPOOL_BASE_USDC, "base", "USDC"),
                                           (TIDEPOOL_BASE_USDT, "base", "USDT"),
                                           (TIDEPOOL_ETH_USDC, "eth", "USDC"),
                                           (TIDEPOOL_ETH_USDT, "eth", "USDT")])
RELAY_TOKENS = {
    TRON: (USDT, 6), TON: (GRAM, 9), BASE: (USDC, 6),
}
REFUND = "TD5gsCwxykWsLN9aPrq2TAfNjByuZKYp4E"
RECIPIENT = "0:" + "ab" * 32
FEE_RECIPIENT = "0x0000000000000000000000000000000000000001"
ORDER = {
    "input": {"asset": "USDT", "network": "tron"},
    "output": {"asset": "GRAM", "network": "ton", "amount": "150"},
    "recipient": RECIPIENT,
    "refund_address": REFUND,
}


def address(value):
    alphabet = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
    data = b"\x41" + hashlib.sha256(value.encode()).digest()[:20]
    check = hashlib.sha256(hashlib.sha256(data).digest()).digest()[:4]
    integer = int.from_bytes(data + check, "big")
    result = ""
    while integer:
        integer, remainder = divmod(integer, 58)
        result = alphabet[remainder] + result
    return result


def quote_amounts(amount, exact_output, source_decimals, target_decimals, relay):
    # Relay prices the same output more cheaply than 1Click.
    price = 100 if relay else 102
    if exact_output:
        numerator = amount * 10**source_decimals * price
        denominator = 10**target_decimals * 100
        return (numerator + denominator - 1) // denominator, amount
    return amount, amount * 10**target_decimals * 100 // (10**source_decimals * price)


class Providers(ThreadingHTTPServer):
    def __init__(self):
        super().__init__(("127.0.0.1", 0), Handler)
        self.lock = threading.Lock()
        self.requests = {}
        self.near = {}
        self.states = {}
        self.proof = set()
        self.fees = set()
        self.route_quotes = 0


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def send_json(self, value, status=200):
        body = json.dumps(value).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        path = urlsplit(self.path)
        query = parse_qs(path.query)
        if path.path == "/v0/tokens":
            self.send_json(TOKENS)
        elif path.path == "/v0/status":
            deposit = query["depositAddress"][0]
            with self.server.lock:
                quote = self.server.near.get(deposit)
                state = self.server.states.get(deposit)
            if not quote or state != "success":
                self.send_json({"status": "PENDING_DEPOSIT"})
                return
            self.send_json({"status":"SUCCESS","quoteResponse":quote,"swapDetails":{
                "amountOut":quote["quote"]["amountOut"], "originChainTxHashes":[{"hash":"tron-" + deposit}],
                "destinationChainTxHashes":[{"hash":deposit}], "nearTxHashes":["near-" + deposit],
                "intentHashes":["intent-" + deposit],
            }})
        elif path.path == "/requests/v3":
            deposit = query["depositAddress"][0]
            with self.server.lock:
                quote = self.server.requests[deposit]
                status = self.server.states.get(deposit, "waiting")
                fee_credited = deposit in self.server.fees
            row = {
                "id": "refreshed-id-" + deposit,
                "status": status, "recipient": quote["recipient"], "refundTo": quote["refundTo"],
                "depositAddress": {
                    "address": deposit, "type": "strict",
                    "depositTxHash": None if status == "waiting" else "tron-" + deposit,
                },
                "data": {"outTxs": [{
                    "chainId": TRON if status == "refund" else TON, "status": "success",
                    "txHash": deposit,
                    "stateChanges": [{
                        "address": REFUND, "change": {
                            "data": {"tokenAddress": USDT}, "balanceDiff": "149000000",
                        },
                    }] if status == "refund" else [],
                }], "appFees": {
                    "currency": {"symbol": "USDC", "decimals": 6},
                    "actual": [{"recipient": FEE_RECIPIENT, "amount": "123456"}] if fee_credited else [],
                }},
            }
            self.send_json({"requests": [row]})
        elif path.path in ("/api/v3/transactions", "/api/v3/transactionsByMessage"):
            deposit = query.get("hash", query.get("msg_hash", [""]))[0]
            with self.server.lock:
                proofs = deposit in self.server.proof
                quote = self.server.requests.get(deposit)
            self.send_json({"transactions": [{
                "hash": "ton-" + deposit, "account": RECIPIENT,
                "description": {"aborted": False},
                "in_msg": {
                    "destination": RECIPIENT, "source": "0:" + "bc" * 32,
                    "bounced": False, "value": quote["amount"],
                },
            }] if proofs and quote else []})
        else:
            self.send_json({}, 404)

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        expiry = int(time.time()) + 900
        if self.path == "/v0/quote":
            ids = {token["assetId"]: token for token in TOKENS}
            source, target = ids[body["originAsset"]], ids[body["destinationAsset"]]
            if target["assetId"] in (TIDEPOOL_ETH_USDT, TIDEPOOL_BASE_USDT):
                required = TIDEPOOL_BASE_USDC if target["assetId"] == TIDEPOOL_ETH_USDT else TIDEPOOL_ETH_USDC
                if source["assetId"] != required:
                    self.send_json({"error": "wrong testnet source contract"}, 400)
                    return
            amount_in, amount_out = quote_amounts(
                int(body["amount"]), body["swapType"] == "EXACT_OUTPUT",
                source["decimals"], target["decimals"], False,
            )
            quote_id = str(uuid4())
            deposit = address(quote_id)
            response = {"correlationId": quote_id, "quoteRequest": body, "quote": {
                "quoteId": quote_id, "amountIn": str(amount_in), "amountOut": str(amount_out),
                "depositAddress": deposit if not body["dry"] else None,
                "deadline": datetime.fromtimestamp(expiry, timezone.utc).isoformat(),
            }}
            if not body["dry"] and source["blockchain"] == "tron" and target["blockchain"] == "ton":
                with self.server.lock:
                    self.server.near[deposit] = response
                    self.server.requests[deposit] = {"amount": str(amount_out)}
            self.send_json(response)
        elif self.path == "/quote/v3":
            if not body["indicativeQuote"] and body["amount"] == "152000000000":
                self.send_json({"errorCode":"NO_QUOTES"}, 400)
                return
            source, target = body["originChainId"], body["destinationChainId"]
            amount_in, amount_out = quote_amounts(
                int(body["amount"]), body["tradeType"] == "EXACT_OUTPUT",
                RELAY_TOKENS[source][1], RELAY_TOKENS[target][1], True,
            )
            def amount(chain, atomic):
                token, decimals = RELAY_TOKENS[chain]
                return {"currency": {"chainId": chain, "address": token, "decimals": decimals},
                        "amount": str(atomic)}
            quote_id = str(uuid4())
            deposit = address(quote_id)
            steps = []
            with self.server.lock:
                self.server.route_quotes += 1
                if not body["indicativeQuote"]:
                    assert body["strict"] and body["tradeType"] == "EXACT_OUTPUT"
                    self.server.requests[deposit] = body
                    steps = [{"id": "deposit", "depositAddress": {"type": "strict", "address": deposit}}]
            self.send_json({"requestId": quote_id, "steps": steps, "details": {
                "recipient": body["recipient"],
                "currencyIn": amount(source, amount_in), "currencyOut": amount(target, amount_out),
            }, "fees": {"app": {"amount": "150000"}},
                "protocol": {"v2": {"orderData": {"output": {"deadline": expiry}}}}})
        elif self.path == "/v0/transactions":
            self.send_json({"transactions":[
                {"transaction":{"hash":hash}, "receipts":[{
                    "receipt":{"receipt_id":"receipt-" + hash,"receiver_id":"intents.near"},
                    "execution_outcome":{"outcome":{"status":{"SuccessValue":""},"logs":[
                        "EVENT_JSON:" + json.dumps({"standard":"dip4","event":"transfer","data":[{
                            "intent_hash":"intent-" + hash.removeprefix("near-"),
                            "receiver_id":"fees.near","tokens":{TOKENS[0]["assetId"]:"654321"},
                        }]})
                    ]}}
                }]} for hash in body["tx_hashes"]
            ]})
        else:
            self.send_json({}, 404)


def wait_until(check, timeout=45):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if result := check():
            return result
        time.sleep(0.1)
    raise AssertionError("timed out waiting for fixture state")


def jwt(user, secret):
    def encode(data):
        return base64.urlsafe_b64encode(data).rstrip(b"=")
    claims = encode(json.dumps({"sub": str(user), "exp": int(time.time()) + 3600}).encode())
    data = b"eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9." + claims
    return (data + b"." + encode(hmac.digest(secret.encode(), data, "sha256"))).decode()


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--backend", type=Path, required=True)
    binary = parser.parse_args().backend.resolve()
    providers = Providers()
    threading.Thread(target=providers.serve_forever, daemon=True).start()
    try:
        with tempfile.TemporaryDirectory(prefix="pay3flow-routes-") as directory:
            exercise(binary, providers, Path(directory))
    finally:
        providers.shutdown()
        providers.server_close()


def exercise(binary, providers, root):
    pg_port, app_port = free_port(), free_port()
    ds = root / "pg"
    merchant, owner, outsider = uuid4(), uuid4(), uuid4()
    secret = secrets.token_hex(32)
    fixture = f"http://127.0.0.1:{providers.server_port}"
    origin = f"http://127.0.0.1:{app_port}"
    config = root / "config.toml"
    config.write_text(f'''
http_addr = "127.0.0.1:{app_port}"
ap_origin = "{origin}"
ap_key_path = "{root}/key.pem"
p2p_search_enabled = false
wallet_execution_enabled = false
near_intents_url = "{fixture}"
symbiosis_url = "{fixture}"
b2b_enabled = true
b2b_tidepool_checkout = true
b2b_route_pilot_merchant = "{merchant}"
b2b_route_pilot_env = "test"
b2b_route_execution = true
b2b_relay_url = "{fixture}"
b2b_relay_execution = true
b2b_ton_proof_url = "{fixture}"
b2b_near_fee_index_url = "{fixture}"
b2b_base_gas_usdc = "0.12"
''')
    env = dict(os.environ, PAY3FLOW_CONFIG_FILE=str(config),
               DATABASE_URL=f"postgres://pilot@127.0.0.1:{pg_port}/postgres",
               JWT_SECRET=secret, REDIS_URL="", B2B_FEE_RECIPIENT="fees.near",
               B2B_RELAY_FEE_RECIPIENT=FEE_RECIPIENT, B2B_RELAY_API_KEY="fixture")
    psql = ["psql", "-XAt", "-h", "127.0.0.1", "-p", str(pg_port), "-U", "pilot", "postgres", "-c"]
    subprocess.run(["initdb", "-D", str(ds), "-U", "pilot", "-A", "trust", "--no-locale", "-E", "UTF8"],
                   check=True, stdout=subprocess.DEVNULL)
    subprocess.run(["pg_ctl", "-D", str(ds), "-l", str(root / "pg.log"), "-o",
                    f"-p {pg_port} -h 127.0.0.1 -k {root}", "start"], check=True, stdout=subprocess.DEVNULL)
    app = None
    bearer, other = jwt(owner, secret), jwt(outsider, secret)
    def api(path, body=None, token=bearer, key=None):
        headers = {"Accept":"application/json"}
        if token:
            headers["Authorization"] = "Bearer " + token
        if body is not None:
            headers["Content-Type"] = "application/json"
        if key:
            headers["Idempotency-Key"] = key
        request = Request(origin + path, json.dumps(body).encode() if body is not None else None, headers)
        opener = build_opener(ProxyHandler({}))
        try:
            response = opener.open(request, timeout=12)
        except HTTPError as error:
            response = error
        with response:
            payload = response.read()
            return response.status, json.loads(payload) if "json" in response.headers.get("content-type", "") else payload
    def ready():
        try:
            return api("/health/ready", token=None)[0] == 200
        except URLError:
            return False
    def start():
        process = subprocess.Popen([binary], cwd=root, env=env, stdout=log, stderr=subprocess.STDOUT)
        try:
            wait_until(ready)
        except BaseException:
            stop(process)
            raise
        return process
    def stop(process):
        process.terminate()
        try:
            process.wait(10)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
    checkout = "/api/b2b/routes/checkout"
    preview = "/api/b2b/routes/preview"
    payments = "/api/v1/payments"
    quotes = "/api/v1/quotes"
    transfers = "/api/v1/transfers"
    test_order = {**ORDER, "env": "test"}

    def issue_token(merchant_token, name, scopes):
        code, project = api("/api/b2b/projects", {"name": name}, token=merchant_token)
        assert code == 201, project
        code, issued = api(f"/api/b2b/projects/{project['id']}/tokens",
                           {"name": name, "scopes": scopes}, token=merchant_token)
        assert code == 201, issued
        return issued["secret"]

    with (root / "app.log").open("w+") as log:
        try:
            # Production applies these migrations in SWAP before B2B starts.
            migrations = Path(__file__).resolve().parents[2] / "shared/migrations"
            for name in ("schema", "b2b", "b2b_api_keys", "b2b_wallet_login"):
                subprocess.run(psql[:-1] + ["-v", "ON_ERROR_STOP=1", "-f", migrations / f"{name}.sql"],
                               check=True, stdout=log, stderr=log)
            app = start()
            subprocess.run(psql + [f"""
                INSERT INTO users (id,email) VALUES ('{owner}','pilot@example.invalid'), ('{outsider}','other@example.invalid');
                INSERT INTO b2b_merchants (id,user_id,name,status) VALUES ('{merchant}','{owner}','pilot','active');
                """], check=True, stdout=subprocess.DEVNULL)
            assert api("/api/b2b/routes")[1]["env"] == "test"
            assert api(preview, ORDER, token=None)[0] == 401
            assert api(preview, ORDER, token=other)[0] == 400
            assert api(preview, {**ORDER, "env": "live"})[0] == 400
            assert api(checkout, {**ORDER, "env": "live"}, key=str(uuid4()))[0] == 400
            integration = issue_token(bearer, "Billing", ["orders:read", "orders:write"])
            reader = issue_token(bearer, "Reader", ["orders:read"])
            stranger = issue_token(other, "Other merchant", ["orders:write"])
            assert api("/api/b2b/testnet", token=None)[0] == 401
            assert api("/api/b2b/testnet") == (200, {"available": True})

            def test_checkout_path(project_name):
                project = next(project for project in api("/api/b2b/projects")[1] if project["name"] == project_name)
                tokens = f"/api/b2b/projects/{project['id']}/tokens"
                selected = api(tokens)[1][0]
                return f"{tokens}/{selected['id']}/test-checkout"

            test_path = test_checkout_path("Billing")
            reader_path = test_checkout_path("Reader")
            tidepool = {"source": "base", "amount": "2", "recipient": "0x" + "ab" * 20,
                        "refund_address": "0x" + "cd" * 20}
            assert api(test_path, tidepool, token=None, key="tidepool")[0] == 401
            assert api(test_path, tidepool, token=integration, key="tidepool")[0] == 401
            assert api(test_path, tidepool, token=other, key="tidepool")[0] == 404
            assert api(reader_path, tidepool, key="tidepool")[0] == 403
            assert api(test_path, {**tidepool, "env": "live"}, key="tidepool")[0] == 422
            assert api(test_path, tidepool)[0] == 400
            code, tidepool_checkout = api(test_path, tidepool, key="tidepool")
            assert code == 200 and tidepool_checkout["quote"]["output_asset_id"] == TIDEPOOL_ETH_USDT, tidepool_checkout
            assert api(test_path, tidepool, key="tidepool") == (200, tidepool_checkout)
            assert api(test_path, {**tidepool, "source": "ethereum"}, key="tidepool")[0] == 409
            reverse_code, reverse = api(test_path, {**tidepool, "source": "ethereum"}, key="tidepool-reverse")
            assert reverse_code == 200 and reverse["quote"]["output_asset_id"] == TIDEPOOL_BASE_USDT, reverse
            tidepool_status = f"{transfers}/{tidepool_checkout['order_id']}"
            assert api(tidepool_status, token=integration)[1]["env"] == "test"
            assert api(tidepool_status, token=reader)[0] == 404
            _, hosted = api("/pay/" + tidepool_checkout["token"], token=None)
            assert all(label in hosted for label in (b"Base Sepolia", b"Ethereum Sepolia", b"Testnet payment"))
            assert api(preview, ORDER, token=reader)[0] == 403
            assert api(preview, ORDER, token=stranger)[0] == 404
            assert api(preview, {**ORDER, "env": "live"}, token=integration)[0] == 400
            assert api(payments, {**ORDER, "env": "live"}, token=integration)[0] == 400
            code, outside_pilot = api(payments, ORDER, token=stranger, key="outside-pilot")
            assert code == 200 and outside_pilot["quote"]["provider"] == "near-intents", outside_pilot
            assert api(preview, ORDER)[0] == 202
            def snapshot():
                code, payload = api(preview, ORDER)
                return payload if code == 200 else None
            result = wait_until(snapshot)
            assert [route["providers"] for route in result["routes"]][:2] == [["relay"], ["near-intents"]], result
            assert len(result["routes"]) == 4 and sum(route["can_checkout"] for route in result["routes"]) == 2
            assert api(preview, ORDER, token=integration) == (200, result)

            def sample(_):
                samples = []
                body = json.dumps(ORDER).encode()
                headers = {"Authorization": "Bearer " + bearer, "Content-Type": "application/json"}
                connection = HTTPConnection("127.0.0.1", app_port, timeout=5)
                try:
                    for _ in range(50):
                        started = time.monotonic()
                        connection.request("POST", preview, body, headers)
                        response = connection.getresponse()
                        response.read()
                        if response.status == 200:
                            samples.append((time.monotonic() - started) * 1000)
                    return samples
                finally:
                    connection.close()
            with concurrent.futures.ThreadPoolExecutor(max_workers=20) as pool:
                timings = [elapsed for seq in pool.map(sample, range(20)) for elapsed in seq]
            assert len(timings) >= 900, len(timings)
            p95 = statistics.quantiles(timings, n=100)[94]
            print(f"FastQuote p95 {p95:.1f} ms, {len(timings)} warm samples at concurrency 20", flush=True)
            assert p95 <= 50, p95

            with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
                replies = list(pool.map(lambda _: api(payments, ORDER, token=integration, key="billing-checkout"), range(2)))
            assert replies[0] == replies[1], replies
            code, payment = replies[0]
            assert code == 200 and payment["quote"]["provider"] == "relay", payment
            assert api(payments, test_order, token=integration, key="billing-checkout") == (200, payment)
            code, merchant_payment = api(payments, test_order, key="billing-checkout")
            assert code == 200 and merchant_payment["quote"]["provider"] == "relay", merchant_payment
            assert merchant_payment["order_id"] != payment["order_id"]
            order_path = f"{transfers}/{payment['order_id']}"
            code, project_order = api(order_path, token=integration)
            assert code == 200 and project_order["env"] == "test", project_order
            assert api(order_path, token=reader)[0] == 404

            with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
                replies = list(pool.map(lambda _: api(quotes, test_order, key="routed-quote"), range(2)))
            assert replies[0] == replies[1], replies
            code, quote = replies[0]
            assert code == 200 and quote["provider"] == "relay", quote
            code, transfer = api(transfers, {"quote_id": quote["quote_id"], "env": "test"}, key="routed-transfer")
            assert code == 200 and transfer["status"] == "awaiting_deposit", transfer
            assert transfer["quote"]["deposit_address"] == quote["deposit_address"]

            assert api(checkout, ORDER)[0] == 400
            stable = str(uuid4())
            with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
                replies = list(pool.map(lambda _: api(checkout, ORDER, key=stable), range(2)))
            assert all(code == 200 for code, _ in replies), replies
            first, replay = (payload for _, payload in replies)
            assert first["order_id"] == replay["order_id"] and first["quote"]["provider"] == "relay"
            assert api(checkout, {**ORDER, "output": {**ORDER["output"], "amount":"151"}}, key=stable)[0] == 409
            deposit = payment["quote"]["deposit_address"]
            pay = "/pay/" + payment["token"] + "/status"
            with providers.lock:
                providers.states[deposit] = "failure"
            wait_until(lambda: api(pay, token=None)[1]["status"] == "processing")
            stop(app)
            app = start()
            with providers.lock:
                providers.states[deposit] = "success"
            assert api(pay, token=None)[1]["status"] == "processing"
            with providers.lock:
                providers.proof.add(deposit)
            wait_until(lambda: api(pay, token=None)[1]["status"] == "paid")
            assert "confirmed_platform_fee" not in api(order_path, token=integration)[1]
            with providers.lock:
                providers.fees.add(deposit)
            def confirmed_fee():
                return api(order_path, token=integration)[1].get("confirmed_platform_fee")
            assert wait_until(confirmed_fee) == {"asset": "USDC", "amount": "0.123456"}

            code, refund_order = api(checkout, ORDER, key=str(uuid4()))
            assert code == 200
            with providers.lock:
                providers.states[refund_order["quote"]["deposit_address"]] = "refund"
            wait_until(lambda: api("/pay/" + refund_order["token"] + "/status", token=None)[1]["status"] == "refunded")
            assert "confirmed_platform_fee" not in api("/api/v1/transfers/" + refund_order["order_id"])[1]
            code, fallback = api(checkout, {**ORDER, "output": {**ORDER["output"], "amount":"152"}}, key=str(uuid4()))
            assert code == 200 and fallback["quote"]["provider"] == "near-intents", fallback
            deposit = fallback["quote"]["deposit_address"]
            with providers.lock:
                providers.states[deposit] = "success"
                providers.proof.add(deposit)
            fallback_status = "/api/v1/transfers/" + fallback["order_id"]
            paid = wait_until(lambda: (payload if (payload := api(fallback_status)[1])["status"] == "paid" else None))
            assert paid["confirmed_platform_fee"] == {"asset": "USDT", "amount": "0.654321"}

            stop(app)
            config.write_text(config.read_text().replace("b2b_route_execution = true", "b2b_route_execution = false"))
            app = start()
            for path, body, token in [(checkout, ORDER, bearer), (payments, ORDER, integration),
                                      (payments, test_order, bearer), (quotes, test_order, bearer)]:
                code, payload = api(path, body, token=token, key="disabled-issuance")
                assert code == 503, (path, code, payload)
            assert api(payments, ORDER, token=integration, key="billing-checkout")[1]["order_id"] == payment["order_id"]
            assert api(fallback_status)[1]["confirmed_platform_fee"] == paid["confirmed_platform_fee"]
            print("Route pilot passed B2B checkout and transfer, project isolation, ranking, replay, issuance gate, TON proof, fee and refund.", flush=True)
        except Exception:
            log.seek(0)
            print(log.read()[-5000:])
            raise
        finally:
            if app:
                stop(app)
            subprocess.run(["pg_ctl", "-D", str(ds), "-m", "fast", "stop"], check=True, stdout=subprocess.DEVNULL)


if __name__ == "__main__":
    main()
