"""Exercise the B2B token boundary against a loopback development fixture."""

import argparse
import json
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

    revoke = f"{tokens_a}/{issued['token']['id']}"
    api(revoke, 404, method="DELETE", bearer=stranger)
    api(revoke, 204, method="DELETE", bearer=owner)
    api(revoke, 204, method="DELETE", bearer=owner)
    api(transfer, 401, bearer=secret)
    print("B2B token creation, permissions, project isolation, one-time secret, and revocation passed")


if __name__ == "__main__":
    main()
