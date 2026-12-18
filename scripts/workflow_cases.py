"""Synthetic fixtures for the compatibility profile tests.

No remote repositories, exports, real identities, or imported credentials.
"""
from copy import deepcopy
from dataclasses import dataclass

OIDC = "openid-connect"
NAMES = ("strimzi", "proxy", "airflow", "quarkus", "jhipster", "argo", "grafana")


@dataclass
class Case:
    name: str
    before: dict
    after: dict
    select: list[str]
    target: str
    path: str
    op: str
    value: object
    id_only: bool = False

    def assertion(self):
        return {"path": self.path, "check": {"op": self.op, "value": self.value}}


def mapper(kind, name, **config):
    return dict(name=name, protocol=OIDC, protocolMapper="oidc-" + kind + "-mapper",
                config={"access.token.claim": "true", **config})


def role_mapper(claim, realm=False):
    return mapper("usermodel-" + ("realm" if realm else "client") + "-role", claim,
                  **{"claim.name": claim, "multivalued": "true", "jsonType.label": "String"})


def scope(name, *mappers):
    return dict(name=name, protocol=OIDC, protocolMappers=list(mappers))


def client(name, service=False):
    return dict(clientId=name, enabled=True, publicClient=not service, protocol=OIDC,
                standardFlowEnabled=not service, serviceAccountsEnabled=service,
                fullScopeAllowed=True, defaultClientScopes=["roles"], optionalClientScopes=[])


def scenario(name):
    """One isolated realm per workflow, preserving only the settings under study."""
    target = dict(strimzi="stream", quarkus="backend", proxy="gateway", airflow="scheduler",
                  jhipster="web", argo="deploy", grafana="charts")[name]
    service = name in ("strimzi", "quarkus")
    app = client(target, service or name == "airflow")
    roles = scope("roles", role_mapper("realm_access.roles", realm=True),
                  role_mapper("resource_access." + "$" + "{client_id}.roles"))
    config = dict(realm="lab", enabled=True, sslRequired="none", registrationAllowed=False,
                  clients=[app], users=[], clientScopes=[roles], roles={"client": {}})
    users = config["users"]
    selection = []
    if service:
        selection += ["--service", target]
        affected = f"service/{target}"
    else:
        config["clients"].append(client("inspector", True))
        users.append(dict(username="service-account-inspector", enabled=True,
                          serviceAccountClientId="inspector",
                          clientRoles={"realm-management": [
                              "view-users", "view-clients", "view-realm", "query-users", "query-clients"]}))
        users.append(dict(username="member", enabled=True))
        selection += ["--client", target, "--user", "member", "--evaluator", "inspector"]
        affected = f"user/member/{target}"
    if name in ("strimzi", "proxy", "airflow"):
        selection += ["--user", "control"] if not service else []
        if not service:
            users.append(dict(username="control", enabled=True))

    op = "contains"
    if name == "strimzi":
        # Keep the service-account count of the public test realm, omit Authz Services policies.
        for i in range(22):
            config["clients"].append(client(f"worker-{i}", True))
        selection += ["--service", "worker-0"]
        app["protocolMappers"] = [mapper("audience", "broker", **{"included.client.audience": target})]
        path, value = "/aud", [target]
        changed = deepcopy(config)
        changed["clients"][0]["protocolMappers"] = []
    elif name in ("proxy", "airflow"):
        config["roles"]["client"][target] = [{"name": "Reader"}, {"name": "Admin"}]
        users[2]["clientRoles"] = {target: ["Reader"]}
        users[1]["clientRoles"] = {target: ["Reader"] if name == "proxy" else ["Admin"]}
        if name == "airflow":
            selection += ["--service", target]
            app["authorizationServicesEnabled"] = True
        path = f"/resource_access/{target}/roles"
        changed = deepcopy(config)
        if name == "proxy":
            op, value = "exact_set", ["Reader"]
            changed["users"][1]["clientRoles"][target].append("Admin")
        else:
            value = ["Admin"]
            changed["users"][1]["clientRoles"] = {}
    elif name == "quarkus":
        app["protocolMappers"] = [
            mapper("usersessionmodel-note", field,
                   **{"claim.name": field, "user.session.note": note, "jsonType.label": "String"})
            for field, note in [("clientId", "clientId"), ("clientHost", "clientHost"),
                                ("clientAddress", "clientAddress")]
        ]
        path, op, value = "/clientId", "equals", target
        changed = deepcopy(config)
        changed["clients"][0]["protocolMappers"].pop(0)
    elif name == "jhipster":
        config["roles"]["realm"] = [{"name": "ROLE_READER"}]
        users[1]["realmRoles"] = ["ROLE_READER"]
        app["defaultClientScopes"].append("app-roles")
        config["clientScopes"].append(scope("app-roles", role_mapper("roles", realm=True)))
        path, value = "/roles", ["ROLE_READER"]
        changed = deepcopy(config)
        changed["clientScopes"][1]["protocolMappers"] = []
    else:
        config["groups"] = [dict(name="viewers")]
        users[1]["groups"] = ["/viewers"]
        groups = mapper("group-membership", "groups", **{
            "claim.name": "groups", "full.path": "false", "id.token.claim": "true",
            "access.token.claim": "true" if name == "argo" else "false",
            "userinfo.token.claim": "false"})
        path, value = "/groups", ["viewers"]
        if name == "argo":
            app["optionalClientScopes"] = ["groups"]
            selection += ["--scope", "groups"]
            affected += "/scope/groups"
            config["clientScopes"].append(scope("groups", groups))
            changed = deepcopy(config)
            changed["clientScopes"][1]["protocolMappers"][0]["config"]["full.path"] = "true"
        else:
            app["protocolMappers"] = [groups]
            changed = deepcopy(config)
            changed["clients"][0]["protocolMappers"][0]["config"]["id.token.claim"] = "false"
    return Case(name, config, changed, selection, affected, path, op, value, name == "grafana")
