"""Exercise the B2B token boundary against a loopback development fixture."""

import argparse
import json
import time
from urllib.error import HTTPError
from urllib.parse import urlsplit
from urllib.request import ProxyHandler, Request, build_opener
from uuid import uuid4


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--origin", required=True, help="loopback Pay3Flow with disposable data and a mock quote provider")
    args = parser.parse_args()
    url = urlsplit(args.origin)
    if url.scheme != "http" or url.hostname != "127.0.0.1" or url.path or url.query or url.fragment:
        parser.error("--origin must be an explicit HTTP loopback origin")
    http = build_opener(ProxyHandler({}))

    def api(path, status, *, method="GET", bearer=None, value=None, key=None):
        headers = {}
        if bearer:
            headers["Authorization"] = f"Bearer {bearer}"
        if key:
            headers["Idempotency-Key"] = key
        data = None
        if value is not None:
            data = json.dumps(value).encode()
            headers["Content-Type"] = "application/json"
        try:
            response = http.open(Request(args.origin + path, data=data, headers=headers, method=method), timeout=12)
        except HTTPError as error:
            response = error
        with response:
            assert response.status == status, f"{method} {path}: expected {status}, got {response.status}"
            payload = response.read()
            return json.loads(payload) if payload else None, response.headers

    def merchant():
        response, _ = api("/api/auth/register", 200, method="POST",
                          value={"email": f"token-check-{uuid4().hex}@example.invalid", "code": "1234"})
        return response["token"]

    owner, stranger = merchant(), merchant()
    projects = "/api/b2b/projects"
    api(projects, 401)
    a, _ = api(projects, 201, method="POST", bearer=owner, value={"name": "Workspace A"})
    b, _ = api(projects, 201, method="POST", bearer=owner, value={"name": "Workspace B"})
    tokens_a = f"{projects}/{a['id']}/tokens"
    tokens_b = f"{projects}/{b['id']}/tokens"
    request = {"name": "Integration", "scopes": ["orders:read", "orders:write"]}
    api(tokens_a, 404, bearer=stranger)
    api(tokens_a, 404, method="POST", bearer=stranger, value=request)
    api(tokens_a, 400, method="POST", bearer=owner, value={**request, "scopes": ["refunds:write"]})
    issued, headers = api(tokens_a, 201, method="POST", bearer=owner, value=request)
    assert "no-store" in headers["Cache-Control"] and issued["secret"].startswith("sk_test_")
    secret = issued["secret"]
    api(tokens_a, 409, method="POST", bearer=owner, value=request)
    listing, _ = api(tokens_a, 200, bearer=owner)
    assert listing == [issued["token"]] and secret not in json.dumps(listing)
    api(tokens_a, 401, method="POST", bearer=secret, value={**request, "name": "Escalation"})
    read_only, _ = api(tokens_b, 201, method="POST", bearer=owner,
                       value={"name": "Status reader", "scopes": ["orders:read"]})
    catalogue = "/api/v1/receiving-assets"
    api(catalogue, 401)
    api(catalogue, 401, bearer=owner)
    assets, _ = api(catalogue, 200, bearer=read_only["secret"])
    tron_usdt = next(asset for asset in assets
                     if (asset["network"], asset["symbol"], asset["decimals"]) == ("tron", "USDT", 6))
    destination = {"asset_id": tron_usdt["asset_id"], "address": "TBXSw8fM4jpQkGc6zZjsVABFpVN7UvXPdV"}
    checked, _ = api(catalogue + "/validate", 200, method="POST", bearer=secret, value=destination)
    assert checked == tron_usdt
    api(catalogue + "/validate", 400, method="POST", bearer=secret,
        value={**destination, "address": "receiver.near"})

    payments = "/api/v1/payments"
    checkout = {"input": {"asset": "TRX", "network": "tron"},
                "output": {"asset": "USDT", "network": "tron", "amount": "25.00"},
                "recipient": "TBXSw8fM4jpQkGc6zZjsVABFpVN7UvXPdV",
                "refund_address": "TD5gsCwxykWsLN9aPrq2TAfNjByuZKYp4E"}
    api(payments, 403, method="POST", bearer=read_only["secret"], value=checkout)
    api(payments, 400, method="POST", bearer=secret, value={**checkout, "env": "live"})
    order, _ = api(payments, 200, method="POST", bearer=secret, value=checkout, key="example")
    replay, _ = api(payments, 200, method="POST", bearer=secret, value=checkout, key="example")
    assert replay["order_id"] == order["order_id"]
    transfer = f"/api/v1/transfers/{order['order_id']}"
    status, _ = api(transfer, 200, bearer=secret)
    assert status["env"] == "test" and status["kind"] == "checkout"
    api(transfer, 404, bearer=read_only["secret"])
    api(transfer, 404, bearer=stranger)
    pinned = {**checkout, "output": {**checkout["output"], "asset_id": tron_usdt["asset_id"]}}
    exact, _ = api(payments, 200, method="POST", bearer=secret, value=pinned, key="pinned-asset")
    assert exact["quote"]["output_asset_id"] == tron_usdt["asset_id"]
    api(payments, 409, method="POST", bearer=secret, value=checkout, key="pinned-asset")

    activity = "/api/b2b/activity"
    api(activity, 401)
    api(f"{activity}?period=1y", 400, bearer=owner)
    usage, headers = api(activity, 200, bearer=owner)
    assert "no-store" in headers["Cache-Control"], "activity must not be cached"
    assert usage["period"] == "7d" and usage["bucket"] == "day" and usage["timezone"] == "UTC"
    assert len(usage["series"]) == 7 and usage["series"][-1]["partial"], "today is partial"
    assert {key["name"] for key in usage["keys"]} == {"Integration", "Status reader"}
    assert secret not in json.dumps(usage), "activity must never carry a secret"
    hourly, _ = api(f"{activity}?period=24h", 200, bearer=owner)
    assert hourly["bucket"] == "hour" and len(hourly["series"]) == 24
    scoped, _ = api(f"{projects}/{a['id']}/activity", 200, bearer=owner)
    assert [key["name"] for key in scoped["keys"]] == ["Integration"], "activity is project-scoped"
    api(f"{projects}/{a['id']}/activity", 404, bearer=stranger)

    def counted(name):
        """Usage is written off the response path, so poll for the counter."""
        for _ in range(20):
            snapshot, _ = api(activity, 200, bearer=owner)
            entry = next(key for key in snapshot["keys"] if key["name"] == name)
            if entry["requests_today"]:
                return entry
            time.sleep(0.25)
        raise AssertionError(f"{name}: usage was never recorded")

    integration = counted("Integration")
    assert integration["last_used_at"] and integration["daily_request_limit"] == 0

    api(tokens_b, 400, method="POST", bearer=owner,
        value={"name": "Negative", "scopes": ["orders:read"], "daily_request_limit": -1})
    metered, _ = api(tokens_b, 201, method="POST", bearer=owner,
                     value={"name": "Metered", "scopes": ["orders:read"], "daily_request_limit": 1})
    assert metered["token"]["daily_request_limit"] == 1 and metered["token"]["requests_today"] == 0
    transfers = "/api/v1/transfers"
    api(transfers, 200, bearer=metered["secret"])
    assert counted("Metered")["requests_today"] >= 1
    _, limited = api(transfers, 429, bearer=metered["secret"])
    assert limited["X-RateLimit-Limit"] == "1" and limited["X-RateLimit-Remaining"] == "0"
    assert int(limited["Retry-After"]) >= 0 and int(limited["X-RateLimit-Reset"]) > 0

    revoke = f"{tokens_a}/{issued['token']['id']}"
    api(revoke, 404, method="DELETE", bearer=stranger)
    api(revoke, 204, method="DELETE", bearer=owner)
    api(revoke, 204, method="DELETE", bearer=owner)
    api(transfer, 401, bearer=secret)
    print("B2B token creation, permissions, project isolation, one-time secret, usage activity, "
          "daily limits, and revocation passed")


if __name__ == "__main__":
    main()
