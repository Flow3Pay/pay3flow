#!/usr/bin/env python3
"""Exercise four local backend processes with a disposable PostgreSQL cluster.

Run from the repository root with Ruby after cargo build --bins. POSTGRES_BIN
points to the directory containing initdb and pg_ctl. CADDY may point to an
alternate binary. No environment credentials are passed to the processes.
"""
import contextlib
import http.client
import json
import os
from pathlib import Path
import runpy
import secrets
import socket
import subprocess
import sys
import tempfile
import threading
import time

checks = runpy.run_path("experiments/backend-services.py")
pg = Path(os.environ["POSTGRES_BIN"]).resolve()
binaries = Path("target/debug").resolve()


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def request(port, path, data=None, headers=None, status=200):
    with contextlib.closing(http.client.HTTPConnection("127.0.0.1", port, timeout=10)) as client:
        client.request("GET" if data is None else "POST", path, None if data is None else json.dumps(data),
                       {"Content-Type": "application/json", **(headers or {})})
        response = client.getresponse()
        assert response.status == status, (port, path, response.status, status)
        return response.read(), response.headers


def stop(process):
    if process.poll() is None:
        process.terminate()
    process.wait()


def run(directory):
    mock = runpy.run_path("b2b/tests/b2b-route-pilot.py")
    mock["TOKENS"].append(dict(assetId="nep141:tron.omft.near", blockchain="tron", symbol="TRX", decimals=6))
    ports, processes = {}, {}
    signing, encryption = secrets.token_hex(32), secrets.token_hex(32)
    db_port = free_port()
    wallets = directory / "wallets.json"
    endpoints = ["https://127.0.0.1:1", "https://127.0.0.1:2"]
    wallets.write_text(json.dumps({
        "public_offers_enabled": True, "p2p_enabled": True, "temp_wallets": True,
        "relay_origin": endpoints[0], "ethereum_rpc": endpoints,
        "everscale_graphql": endpoints, "everwallet_code_hashes": ["0" * 64],
    }))
    cluster = directory / "postgres"
    subprocess.run([pg / "initdb", "--no-locale", "-E", "UTF8", "-U", "pay3flow",
                    "-D", cluster], check=True, stdout=subprocess.DEVNULL)
    ctl = [pg / "pg_ctl", "-D", cluster]
    with contextlib.ExitStack() as stack:
        providers = stack.enter_context(mock["Providers"]())
        thread = threading.Thread(target=providers.serve_forever)
        thread.start()
        stack.callback(thread.join)
        stack.callback(providers.shutdown)
        subprocess.run(ctl + ["-l", directory / "postgres.log", "-o",
                       f"-h 127.0.0.1 -p {db_port} -k {directory} -c shared_buffers=12MB", "start"], check=True)
        stack.callback(subprocess.run, ctl + ["stop", "-m", "fast"], check=True)
        for role in checks["ROLES"]:
            port = ports[role] = free_port()
            config = directory / (role + ".toml")
            config.write_text(f'http_addr = "127.0.0.1:{port}"\nap_key_path = "{directory}/key.pem"\n'
                              'b2b_enabled = true\np2p_search_enabled = false\n'
                              'ap_origin = "http://localhost:8080"\n'
                              f'near_intents_url = "http://127.0.0.1:{providers.server_port}"\n')
            env = dict(PAY3FLOW_CONFIG_FILE=str(config), OTC_CONFIG_FILE=str(wallets), TOKIO_WORKER_THREADS="1",
                       DATABASE_URL=f"postgres://pay3flow@127.0.0.1:{db_port}/postgres",
                       JWT_SECRET=signing, SECRETS_KEY=encryption,
                       NO_PROXY="127.0.0.1", HTTP_PROXY="http://127.0.0.1:1", HTTPS_PROXY="http://127.0.0.1:1")
            log = directory / (role + ".log")
            with log.open("wb") as output:
                process = subprocess.Popen([binaries / ("pay3flow-" + role)], cwd=directory, env=env,
                                           stdout=output, stderr=subprocess.STDOUT)
            processes[role] = process
            stack.callback(stop, process)
            for _ in range(300):
                if process.poll() is not None:
                    raise RuntimeError(log.read_text()[-1800:])
                try:
                    request(port, "/health/ready")
                    break
                except ConnectionRefusedError:
                    time.sleep(0.1)
            else:
                raise RuntimeError(f"{role} failed to become ready")
        with checks["gateway"](ports) as public:
            request(public, "/health/ready")
            subprocess.run([sys.executable, "b2b/tests/b2b-token-regression.py",
                            "--origin", f"http://127.0.0.1:{public}"], check=True)
            body, _ = request(public, "/api/auth/register", {"email": "test@example.org", "code": "1234"})
            auth = {"Authorization": "Bearer " + json.loads(body)["token"]}
            request(public, "/api/auth/me", headers=auth)
            request(public, "/api/payments", headers=auth)
            request(public, "/api/otc/config")
            _, headers = request(public, "/api/otc/session", status=401)
            assert "no-store" in headers["Cache-Control"]
            body, _ = request(public, "/api/otc/session/guest", {})
            guest = {"Authorization": "Bearer " + json.loads(body)["token"]}
            request(public, "/api/otc/offers/mine", headers=guest)
            request(public, "/api/otc/session/revoke", {}, headers=guest)
            request(public, "/api/otc/offers/mine", headers=guest, status=401)
            request(public, "/api/b2b/session/chains")
            body, _ = request(public, "/openapi.json")
            assert "/api/v1/quotes" in json.loads(body)["paths"]
            for path in ("/ws/otc", "/ws/rates"):
                request(public, path, headers={"Upgrade": "websocket", "Connection": "Upgrade",
                        "Sec-WebSocket-Version": "13", "Sec-WebSocket-Key": "dGhlIHNhbXBsZSBub25jZQ=="}, status=101)
            for owner, path in zip(checks["ROLES"], ("/api/payments", "/api/auth/me", "/api/otc/config",
                                                    "/api/b2b/session/chains")):
                for role, port in ports.items():
                    if role != owner:
                        request(port, path, status=404)
            print("Four services, shared database, cross-service JWT, API isolation and WebSockets passed")
            subprocess.run(["ruby", "scripts/exchange_flow.rb"], check=True,
                           env=dict(PATH=os.environ["PATH"], BACKEND_URL=f"http://127.0.0.1:{public}"))

            # A failed application must leave unrelated requests on the gateway usable.
            stop(processes["swap"])
            request(public, "/api/otc/config")
            request(public, "/api/b2b/session/chains")
            request(public, "/api/auth/me", headers=auth)
            stop(processes["otc"])
            request(public, "/api/b2b/session/chains")
            stop(processes["b2b"])
            request(public, "/api/auth/me", headers=auth)
            print("Independent service shutdown passed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp:
        run(Path(temp))
