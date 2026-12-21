# CloakSpec performance benchmarks

For an offline review of 10,000 service accounts, the new build took **93 ms** and used **53 MiB** of peak memory. That is about **36% less time and 51% less memory** than the previous build in both runs. A focused Python script finished the same decision comparison in about 71 ms with a smaller report.

For two policy checks on a running Keycloak server, CloakSpec took **15–16 ms**, Hurl took **20–21 ms** and direct Python requests took **36–37 ms**. These are rounded medians from two runs on one Linux host. Server startup, realm import and application requests are outside those measurements.

These results describe the source revision that introduced this page. The [previous build](https://github.com/123jsen/cloakspec/commit/5de70be31c172f4932c04b163d90cf1e211364cf) is its parent. Both were built from source with the same release settings. The downloadable v0.9.0-rc.4 binaries predate the change.

## Offline permission reviews

Each account should be able to read users and must be denied deletion. In the candidate, the last account gains delete access. The candidate also reverses account and scope order. Every tool has to match permissions by identity and target.

Each row gives the median elapsed time in milliseconds and median peak resident memory in MiB. A and B are separate runs. Smaller values are better.

| Accounts | Tool | A ms | A MiB | B ms | B MiB |
|---:|---|---:|---:|---:|---:|
| 1 | CloakSpec | 1.84 | 6.41 | 1.83 | 6.41 |
| 1 | Previous | 1.81 | 6.29 | 1.79 | 6.16 |
| 1 | Python | 12.20 | 11.30 | 12.14 | 11.31 |
| 100 | CloakSpec | 2.46 | 6.74 | 2.46 | 6.86 |
| 100 | Previous | 2.69 | 6.95 | 2.69 | 7.09 |
| 100 | Python | 9.96 | 11.82 | 9.97 | 11.82 |
| 1,000 | CloakSpec | 9.78 | 10.35 | 9.75 | 10.22 |
| 1,000 | Previous | 12.31 | 15.99 | 12.27 | 16.18 |
| 1,000 | Python | 14.72 | 15.52 | 14.68 | 15.55 |
| 10,000 | CloakSpec | 93.42 | 53.27 | 93.31 | 53.22 |
| 10,000 | Previous | 144.97 | 108.71 | 145.65 | 108.59 |
| 10,000 | Python | 70.55 | 54.81 | 70.47 | 54.84 |

CloakSpec reads each fixture case separately and writes JSON directly from evaluated results. This saves the temporary trees that used to hold an entire parsed fixture and a second copy of the report. The input bytes and evaluated results still occupy memory. At one account, the previous build was slightly faster and used slightly less memory.

Both tools read the same three files. The suite uses JSON syntax, which the YAML reader also accepts. CloakSpec runs `review --before … --after … --json` and writes its full report. The [Python control](https://github.com/123jsen/cloakspec/blob/main/testing/benchmarks/offline.py) uses standard library JSON and writes only case, target and decision fields. Its smaller output and narrower input checks matter at scale. Neither command checks a separate rules file in this measurement.

Before timing, the runner compares every decision with the generated expectations, compares both CloakSpec JSON reports as parsed objects, and checks that using the approved input on both sides passes. A mismatch stops the run.

## Live Keycloak policy checks

The [directory sync case](../examples/directory-sync/suite.yaml) asks Keycloak Authorization Services whether one service account can read or delete users. Every client starts fresh against the same warm server within a run. Each gets two tokens, resolves the client, service account, resource server and resource, then evaluates the two scopes separately.

| Client | A ms | A MiB | B ms | B MiB |
|---|---:|---:|---:|---:|
| CloakSpec | 14.93 | 7.37 | 15.61 | 7.55 |
| Previous | 15.73 | 7.29 | 16.24 | 7.47 |
| Python | 36.94 | 17.16 | 35.51 | 17.16 |
| Hurl | 20.86 | 17.58 | 19.83 | 17.39 |

The runner first imports a realm with an unexpected grant. All clients must detect it. Hurl also has to pass when explicitly asked to expect the grant, to distinguish a failed assertion from a broken connection. The runner then creates a fresh approved realm, verifies the expected allow and deny, and times only that successful path.

### What you have to write

The CloakSpec example uses a nine-line suite. The runner substitutes a temporary lab client for the evaluator. The [Python client](https://github.com/123jsen/cloakspec/blob/main/testing/benchmarks/direct.py) takes 56 lines and the [Hurl file](https://github.com/123jsen/cloakspec/blob/main/testing/benchmarks/policy.hurl) takes 77, including whitespace and comments. Both spell out the Keycloak requests and assertions. These counts exclude the shared server setup, credentials and benchmark driver. They describe these examples only.

Use [the comparison guide](choose.md) to choose the level to test. An API can still enforce a different rule after Keycloak returns a decision. Keep [application tests](http.md) for that boundary.

## How to reproduce the measurements

Use a Linux checkout with full history, Rust, Python 3.11 or later, GNU time at `/usr/bin/time` and `taskset`. The commands below build the source revision under test and its parent in separate directories. To find the measured revision from a later checkout, run `git log --diff-filter=A --oneline -- docs/benchmarks.md` and use a checkout of that commit.

```sh
work=$(mktemp -d)
mkdir "$work/previous"
git archive 5de70be31c172f4932c04b163d90cf1e211364cf | tar -x -C "$work/previous"
cargo build --locked --release --manifest-path "$work/previous/Cargo.toml" --target-dir "$work/old"
cargo build --locked --release --target-dir "$work/new"
```

Choose a logical CPU available to your process. The published runs used CPU 4. Omit `--baseline` to measure a single build against the controls. Use `--verify-only` for the offline correctness checks without GNU time.

```sh
taskset -c 4 python3 -m testing.benchmarks \
  --binary "$work/new/release/cloakspec" --baseline "$work/old/release/cloakspec" \
  --rounds 24 > "$work/offline.json"
```

For both workloads, install Hurl and [prepare an isolated local Docker socket](permissions.md#evaluate-the-same-policy-in-keycloak). Set `CLOAKSPEC_DOCKER_HOST` to its absolute Unix socket URL and preload `quay.io/keycloak/keycloak:26.8.3`. The runner starts disposable loopback servers with generated credentials. It needs no access to your realm.

```sh
for trial in samples repeat; do
  taskset -c 4 python3 -m testing.benchmarks \
    --binary "$work/new/release/cloakspec" --baseline "$work/old/release/cloakspec" \
    --rounds 24 --live > "$work/$trial.json" || exit 1
done
```

### Measurement details

- The host used an AMD Ryzen 9 9950X, Ubuntu 26.04.1 x86-64, Linux 7.0.0-48, Rust 1.94.1, Python 3.14.4 and Hurl 8.1.0. Keycloak 26.8.3 ran in a separate container with limits of two CPUs and 1 GiB.
- The [runner](https://github.com/123jsen/cloakspec/tree/main/testing/benchmarks) rotates launch order. Each client gets two warmups and 24 timed launches for each workload. The wall clock includes process startup, input, evaluation and output to the null device. It excludes fixture generation, correctness checks and container setup.
- GNU time records peak RSS in KiB for three additional launches per client and workload. The tables divide the median by 1,024. Memory covers the client process only. The server and benchmark driver are excluded.
- See the individual samples for [run A](https://github.com/123jsen/cloakspec/blob/main/testing/benchmarks/samples.json) and [run B](https://github.com/123jsen/cloakspec/blob/main/testing/benchmarks/repeat.json). The results cover one machine, synthetic permissions and a loopback network. Remote latency, other policy types and full CI jobs can change the cost substantially.
