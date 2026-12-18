# Test a Keycloak database upgrade

Use `migrate` to check whether selected permission decisions survive a version change on the same disposable PostgreSQL database. To compare two independent realm configurations, use [review with two imports](permissions.md#compare-the-directory-sync-policy).

## Prepare the test database

Use a dedicated Linux Docker daemon and the [recipe files](integrations.md). Follow the [socket setup](permissions.md#evaluate-the-same-policy-in-keycloak) and verify the versions with `cloakspec realm versions`. Run only on a trusted test host. The CLI creates the database. It accepts no production database URL.

```sh
docker --host "$CLOAKSPEC_DOCKER_HOST" pull postgres:16-alpine
docker --host "$CLOAKSPEC_DOCKER_HOST" pull quay.io/keycloak/keycloak:26.7.0
docker --host "$CLOAKSPEC_DOCKER_HOST" pull quay.io/keycloak/keycloak:26.8.3
```

## Check a known failure

```sh
p=examples/permissions
cloakspec migrate "$p/suite.yaml" --realm "$p/regression.json" --from 26.7.0 --to 26.8.3
```

Expect exit 1. Two identities have an unexpected permission. The error is already present in the seed realm. A failure on both sides of the upgrade means the seed violated the suite. Compare the before and after decisions before attributing a change to the upgrade.

## Repeat with the approved policy

```sh
p=examples/permissions
cloakspec migrate "$p/suite.yaml" --realm "$p/approved.json" --from 26.7.0 --to 26.8.3
```

Expect six permission checks and exit 0. The older server imports the realm, runs the suite and stops. The newer server opens the same database and runs the suite again. CloakSpec removes the test containers, volume and network.

For your rehearsal, select a [supported forward version pair](compatibility.md), include an allowed and a denied operation and run the approved suite before changing versions. Exit 2 means collection or setup was incomplete. Follow the [cleanup guidance](workflows.md#test-an-upgrade-on-one-database) before retrying. The exercise cannot predict production migration time, rolling deployment behavior or rollback safety.
