"""Direct HTTP control for a single disposable directory-sync service."""
from http.client import HTTPConnection
import json
import os
import sys
from urllib.parse import urlencode


def check(port):
    conn = HTTPConnection("127.0.0.1", port, timeout=10)

    def request(path, headers, body=None):
        conn.request("GET" if body is None else "POST", path, body, headers)
        response = conn.getresponse()
        if response.status != 200:
            raise ValueError(f"unexpected HTTP {response.status}")
        return json.load(response)

    def token(client, key):
        form = urlencode(dict(grant_type="client_credentials", client_id=client,
                              client_secret=os.environ[key]))
        return request("/realms/lab/protocol/openid-connect/token",
                       {"Content-Type": "application/x-www-form-urlencoded"}, form)["access_token"]

    token("sync", "CLOAKSPEC_SYNC")
    auth = {"Authorization": "Bearer " + token("inspector", "CLOAKSPEC_INSPECTOR")}
    clients = "/admin/realms/lab/clients"
    caller, = request(clients + "?clientId=sync", auth)
    subject = request(clients + "/" + caller["id"] + "/service-account-user", auth)
    api, = request(clients + "?clientId=directory-api", auth)
    root = clients + "/" + api["id"] + "/authz/resource-server"
    users, = request(root + "/resource?name=users&exactName=true&max=2", auth)
    if (caller["clientId"], subject["enabled"], api["clientId"], users["name"]) != (
            "sync", True, "directory-api", "users"):
        raise ValueError("wrong resource or identity")
    decisions = []
    for scope in ("read", "delete"):
        payload = dict(clientId=caller["id"], userId=subject["id"], context={"attributes": {}},
                       resources=[dict(_id=users["_id"], scopes=[dict(name=scope)])])
        result = request(root + "/policy/evaluate", {**auth, "Content-Type": "application/json"},
                         json.dumps(payload))
        row, = result["results"]
        actual, = row["scopes"]
        if (actual["name"] != scope or row["resource"]["_id"] != users["_id"]
                or result["status"] != row["status"] or row["status"] not in ("PERMIT", "DENY")):
            raise ValueError("inconsistent response")
        decisions.append(row["status"])
    conn.close()
    return decisions


if __name__ == "__main__":
    observed = check(int(sys.argv[1]))
    print(json.dumps(observed))
    # Distinguish a real grant from input or HTTP errors.
    sys.exit(0 if observed == ["PERMIT", "DENY"] else 3)
