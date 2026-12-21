"""Build static CloakSpec guides with markdown-it-py 3 or 4. No web service or deployment."""
import argparse
from html import escape
from html.parser import HTMLParser
import json
from pathlib import Path
import re
import shutil
import tomllib
import zipfile
from urllib.parse import urlsplit
from xml.etree import ElementTree

from markdown_it import MarkdownIt

ROOT = Path(__file__).resolve().parents[2]
PAGES = [
    ("README.md", "index", "Overview", "Test Keycloak permissions and token claims",
     "See who gains or loses access across Keycloak realm changes. Check policy decisions and token claims in CI, and catch missing deny tests with independent rules."),
    ("docs/quickstart.md", "test-keycloak-permissions", "Quickstart", "Test Keycloak permissions with directory sync",
     "Test a service account against a YAML spec, find an unexpected grant, repair the example and catch a missing denial offline."),
    ("docs/integrations.md", "keycloak-integration-recipes", "Integration recipes", "Keycloak integration recipes",
     "Download runnable Keycloak examples for GitHub Actions, Terraform, Argo CD, Grafana, HTTP authorization and database upgrade testing."),
    ("docs/choose.md", "keycloak-testing-options", "Compare approaches", "Choosing a Keycloak testing approach",
     "Compare manual Keycloak policy evaluation, Testcontainers, scripts and CloakSpec. Choose which checks to run in the application."),
    ("docs/benchmarks.md", "benchmarks", "Benchmarks", "CloakSpec performance benchmarks",
     "Compare the time and peak memory of two CloakSpec builds, Python and Hurl. Reproduce offline permission reviews and live Keycloak policy checks on Linux."),
    ("docs/use-cases.md", "keycloak-testing-use-cases", "Use cases", "Choose a Keycloak test",
     "Choose coverage, a single test, a before-and-after review or an API check. Find missing checks and unplanned role grants in the bundled examples."),
    ("docs/workflows.md", "keycloak-permission-coverage", "Find missing tests", "Find missing Keycloak permission tests in CI",
     "Check users and service accounts against independent rules. Compare scope permissions, test a login or a provider, and check whether a denied POST changed stored data."),
    ("docs/permissions.md", "keycloak-authorization-services", "Policy decisions", "Regression testing for Keycloak Authorization Services",
     "Compare Keycloak resource and scope decisions across two disposable realms. See how access can change while roles stay the same."),
    ("docs/getting-started.md", "keycloak-test-realm", "Token claims", "Test token claims in a synthetic Keycloak realm",
     "Draft checks for a client, select users and scopes, and diagnose missing configuration before starting an isolated Keycloak server."),
    ("docs/argo-cd.md", "keycloak-argocd-groups", "Argo CD", "Test Keycloak groups in the Argo CD ID token",
     "Diagnose a leading slash in Argo CD group claims. Check scoped and unscoped ID tokens and compare two Keycloak group mappers."),
    ("docs/grafana.md", "keycloak-grafana-team-sync", "Grafana", "Test Grafana Team Sync group claims in Keycloak",
     "Find missing groups in a Grafana ID token, reproduce the problem with a synthetic Keycloak realm and check the mapper repair."),
    ("docs/http.md", "keycloak-http-authorization", "HTTP enforcement", "Test HTTP authorization after a Keycloak policy check",
     "Run a local HTTP API with Keycloak, send an allowed and a denied POST and check for unexpected changes to stored data."),
    ("docs/upgrade.md", "keycloak-database-upgrade", "Database migration", "Test a Keycloak database upgrade",
     "Rehearse a Keycloak migration on disposable PostgreSQL. Compare a known failure with six approved permission checks on the same database."),
    ("docs/terraform.md", "terraform-keycloak-access", "Terraform plans", "Review a Terraform plan for Keycloak access changes",
     "Test whether a planned Terraform role change grants additional Keycloak access. Compare synthetic imports and trace access changes to the corresponding plan."),
    ("docs/ci.md", "keycloak-ci", "CI integration", "Check Keycloak permissions and claims in CI",
     "Use an independently reviewed baseline and a specific approval to catch a hidden grant. Handle JSON reports and incomplete CI runs."),
    ("docs/cli.md", "cli", "CLI reference", "CLI reference",
     "Choose a CloakSpec command, define claim assertions, approve an intentional change and interpret the report. Includes command aliases."),
    ("docs/compatibility.md", "compatibility", "Compatibility", "Supported Keycloak versions and upgrade checks",
     "Review the tested version range, prerequisites, upgrade procedure and limits of the available evidence."),
    ("SECURITY.md", "security", "Security", "Security and trust boundaries",
     "Learn which inputs require trusted review, how to protect secrets and what to include in a private vulnerability report."),
    ("CONTRIBUTING.md", "contributing", "Contributing", "Develop and test CloakSpec",
     "Find the source modules, test prerequisites and review criteria for a change to CloakSpec."),
    ("CHANGELOG.md", "changes", "Changes", "CloakSpec changes by version",
     "Review command changes, compatibility notes and fixes before upgrading an existing test suite."),
]
ROUTES = {src: slug + ".html" for src, slug, *_ in PAGES}
ASSETS = {"LICENSE", "src/keycloak.txt"}
SITE = "https://123jsen.github.io/cloakspec/"
EXAMPLE = ("suite.yaml", "rules.yaml", "baseline.json", "candidate.json")


# Allowlist the practice inputs. A local export, plan or state file must never enter the download.
CLAIMS = ("approved.json", "proposed.json", "suite.yaml", "baseline.json", "candidate.json")
RECIPES = {
    "examples/directory-sync": (*CLAIMS, "rules.yaml"),
    "examples/integrations/argo-cd": CLAIMS,
    "examples/integrations/grafana": CLAIMS,
    "examples/permissions": (*EXAMPLE, "approved.json", "regression.json"),
    "examples/terraform": ("main.tf",),
    "examples/enforcement": ("app.py", "fixture.py", "operations.yaml", "realm.json",
                             "rules.yaml", "suite.yaml", "write-rules.yaml"),
    "schemas": ("suite.json", "matrix.json", "operations.json"),
    "": ("LICENSE",),
}
RECIPE_PATHS = [Path(folder) / name for folder, names in RECIPES.items() for name in names]


def practice_files(out):
    with zipfile.ZipFile(out / "recipes.zip", "w", zipfile.ZIP_DEFLATED) as archive:
        for rel in RECIPE_PATHS:
            path = ROOT / rel
            if not path.is_file() or path.resolve() != path:
                raise ValueError(path)
            archive.write(path, "cloakspec-recipes/" + rel.as_posix())
        archive.writestr("cloakspec-recipes/README.txt", (
            "CloakSpec integration recipes\n\n"
            "Start here: " + SITE + ROUTES["docs/integrations.md"] + "\n"
            "From this directory, run cloakspec test examples/directory-sync.\n"
            "Expect exit 1. The service unexpectedly gained delete access.\n"
            "Use only synthetic inputs on an isolated host for live tests.\n"
        ))


def assets(out):
    practice_files(out)
    for name in ("cloakspec.svg", "social.png"):
        shutil.copyfile(ROOT / "docs/assets" / name, out / name)
    examples = out / "examples"
    examples.mkdir()
    recording = (ROOT / "examples/terminal.html").read_text()
    (examples / "terminal.html").write_text(recording.replace(SITE, "../"))
    with zipfile.ZipFile(out / "directory-sync.zip", "w", zipfile.ZIP_DEFLATED) as archive:
        for name in EXAMPLE:
            path = ROOT / "examples/directory-sync" / name
            if not path.is_file() or path.is_symlink():
                raise ValueError(path)
            archive.write(path, "directory-sync/" + name)



def render(source, out):
    md = MarkdownIt("commonmark", {"html": False}).enable("table")
    env = {}
    content = (ROOT / source).read_text()
    if source == "README.md":
        content = content.replace("# ![](docs/assets/cloakspec.svg) CloakSpec", "# CloakSpec", 1)
        content = content.replace(" · [Documentation](" + SITE + ")", "", 1)
        # Keep the workflow links without loading live badges in the offline guide.
        content = re.sub(
            r"^\[!\[([^\]]+)\]\(https://github\.com/123jsen/cloakspec/actions/workflows/[^)]+\)\]",
            r"[\1]", content, flags=re.MULTILINE,
        )
    tokens = md.parse(content, env)
    anchors, headings = set(), []
    # Index only the visible text and examples that are rendered into this
    # guide. Keep a separate record for each linkable section.
    sections = {"": ([], [])}
    section = ""

    for index, tok in enumerate(tokens):
        if tok.type == "heading_open":
            label = tokens[index + 1].content.replace("`", "")
            if tok.tag == "h1" and source == "README.md":
                label = PAGES[0][3]
                tokens[index + 1].children[0].content = label
            slug = re.sub(r"[^\w -]", "", label.lower()).replace(" ", "-")
            if not slug or slug in anchors:
                raise ValueError((source, label))
            anchors.add(slug)
            tok.attrSet("id", slug)
            if tok.tag in ("h2", "h3"):
                headings.append((slug, label))
                section = slug
                sections[section] = ([], [])
        if tok.type == "inline" and tokens[index - 1].type != "heading_open":
            sections[section][0].extend(child.content for child in tok.children
                                        if child.type in ("text", "code_inline"))
        elif tok.type in ("fence", "code_block"):
            sections[section][1].append(tok.content)
        for child in tok.children or ():
            if child.type != "link_open":
                continue
            link = child.attrGet("href")
            url = urlsplit(link)
            if link.startswith(SITE):
                dest = link[len(SITE):] or "index.html"
                if dest not in ("index.html", "directory-sync.zip", "recipes.zip", "examples/terminal.html"):
                    raise ValueError(link)
                child.attrSet("href", dest)
                continue
            if url.scheme == "https":
                continue
            if url.scheme or url.netloc or url.query:
                raise ValueError(link)
            path = (ROOT / source).parent / url.path if url.path else ROOT / source
            rel = path.resolve().relative_to(ROOT).as_posix()
            if rel in ROUTES:
                href = ROUTES[rel]
            elif rel in ASSETS or rel.startswith("examples/"):
                if path.is_symlink() or not path.is_file():
                    raise ValueError(path)
                target = out / rel
                target.parent.mkdir(parents=True, exist_ok=True)
                if rel != "examples/terminal.html":
                    shutil.copyfile(path, target)
                href = rel
            else:
                raise ValueError((source, link))
            child.attrSet("href", href + ("#" + url.fragment if url.fragment else ""))
    body = md.renderer.render(tokens, md.options, env)
    return body.replace("<table>", '<div class="table"><table>').replace("</table>", "</table></div>"), headings, sections


class Audit(HTMLParser):
    def __init__(self):
        super().__init__()
        self.anchors, self.links, self.headlines = set(), [], 0

    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        if "id" in a:
            if a["id"] in self.anchors:
                raise ValueError(a["id"])
            self.anchors.add(a["id"])
        self.headlines += tag == "h1"
        if tag in ("script", "img", "link") and a.get("rel") != "canonical":
            if urlsplit(a.get("src", a.get("href", ""))).scheme:
                raise ValueError("Unexpected external dependency")
        if tag in ("a", "link", "script", "img"):
            self.links.append(a.get("href", a.get("src")))


def verify(out, base):
    pages, count = {}, 0
    for source, slug, _, title, description in PAGES:
        path = ROUTES[source]
        html = (out / path).read_text()
        page = Audit()
        page.feed(html)
        if (page.headlines != 1 or f"<title>{escape(title)} | CloakSpec</title>" not in html or escape(description) not in html
                or ('<meta name="robots" content="noindex,nofollow">' in html) != (not base) or ('rel="canonical"' in html) != bool(base)):
            raise ValueError(slug)
        pages[path] = page
    for path, page in pages.items():
        for raw in page.links:
            link = urlsplit(raw)
            if link.scheme == "https":
                continue
            dest = link.path or path
            if not (out / dest).is_file() or (link.fragment and link.fragment not in pages[dest].anchors):
                raise ValueError((path, raw))
            count += 1
    if len({p[3] for p in PAGES}) != len(PAGES) or len({p[4] for p in PAGES}) != len(PAGES):
        raise ValueError("Duplicate page metadata")
    with zipfile.ZipFile(out / "directory-sync.zip") as archive:
        if len(archive.namelist()) != len(EXAMPLE):
            raise ValueError("Unexpected example archive contents")
        for name in EXAMPLE:
            if archive.read("directory-sync/" + name) != (ROOT / "examples/directory-sync" / name).read_bytes():
                raise ValueError(name)
    with zipfile.ZipFile(out / "recipes.zip") as archive:
        prefix = "cloakspec-recipes/"
        expected = [prefix + rel.as_posix() for rel in RECIPE_PATHS] + [prefix + "README.txt"]
        if sorted(archive.namelist()) != sorted(expected):
            raise ValueError("Unexpected recipe archive contents")
        for rel in RECIPE_PATHS:
            if archive.read(prefix + rel.as_posix()) != (ROOT / rel).read_bytes():
                raise ValueError(rel)
    if base:
        image = (out / "social.png").read_bytes()
        if (not image.startswith(b"\x89PNG\r\n\x1a\n") or len(image) >= 1_000_000
                or int.from_bytes(image[16:20], "big") != 1280
                or int.from_bytes(image[20:24], "big") != 640):
            raise ValueError("Expected a 1280 by 640 PNG social preview under 1 MB")
        canonical = {p: base + ("" if p == "index.html" else p) for p in pages}
        for path, url in canonical.items():
            html = (out / path).read_text()
            for expected in (f'rel="canonical" href="{url}"',
                             f'property="og:image" content="{base}social.png"',
                             f'property="og:url" content="{url}"'):
                if expected not in html:
                    raise ValueError((path, expected))
        if [loc.text for loc in ElementTree.parse(out / "sitemap.xml").iterfind(".//{*}loc")] != list(canonical.values()):
            raise ValueError("Incomplete sitemap")
        listing = (out / "llms.txt").read_text()
        if re.findall(r"^\- \[.*?\]\((.*?)\)", listing, re.M) != list(canonical.values()):
            raise ValueError("Guide index differs from canonical URLs")
    elif any((out / name).exists() for name in ("sitemap.xml", "llms.txt")):
        raise ValueError("Unexpected preview index")
    print(f"PASS {len(pages)} pages, {count} internal links and resources, "
          f"{'canonical and sitemap' if base else 'offline noindex preview'}")


def build(out, base):
    if base:
        url = urlsplit(base)
        if (url.scheme != "https" or not url.hostname or url.username or url.password or url.query
                or url.fragment or not base.endswith("/") or not re.fullmatch(r"https://[\w./-]+", base)):
            raise ValueError("Use an HTTPS documentation root ending in /")
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]
    out.mkdir()
    assets(out)
    for asset in ("site.css", "site.js"):
        shutil.copyfile(Path(__file__).with_name(asset), out / asset)
    index, urls = [], []
    for src, slug, label, title, description in PAGES:
        body, headings, sections = render(src, out)
        url = base + ("" if src == "README.md" else ROUTES[src])
        urls.append(url)
        metadata = (f'<link rel="canonical" href="{escape(url)}">' if base else
                    '<meta name="robots" content="noindex,nofollow">')
        if url == SITE:
            metadata += '<meta name="google-site-verification" content="wctEQKeV0jfa6tRnbgdgtOGDv1iu0PQ3fz_WDnXwjQk" />'
        if base:
            metadata += (f'<meta property="og:type" content="website"><meta property="og:url" content="{escape(url)}">'
                         f'<meta property="og:title" content="{escape(title)} | CloakSpec">'
                         f'<meta property="og:description" content="{escape(description)}">'
                         f'<meta property="og:image" content="{escape(base)}social.png">'
                         '<meta property="og:image:alt" content="CloakSpec catches a change from deny to allow for users / delete">'
                         '<meta property="og:image:width" content="1280"><meta property="og:image:height" content="640">'
                         '<meta name="twitter:card" content="summary_large_image">')
        nav = ""
        groups = {"README.md": "Start here", "docs/permissions.md": "Integrations",
                  "docs/cli.md": "Reference", "SECURITY.md": "Project"}
        for page, _, caption, *_ in PAGES:
            if page in groups:
                nav += f"<h2>{groups[page]}</h2>"
            active = ' aria-current="page"' if page == src else ""
            nav += f'<a href="{ROUTES[page]}"{active}>{escape(caption)}</a>'
        for key, heading in [("", title), *headings]:
            href = ROUTES[src] + ("#" + key if key else "")
            text, examples = (" ".join(" ".join(parts).split()) for parts in sections[key])
            index.append([heading, href, label, text if key else description + " " + text, examples])
        toc = "".join(f'<a href="#{key}">{escape(txt)}</a>' for key, txt in headings)
        rail = f'<nav class="rail" aria-label="On this page"><h2>On this page</h2>{toc}</nav>' if toc else ""
        mark = "" if base else ' · Local preview'
        html = f"""<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>{escape(title)} | CloakSpec</title><meta name="description" content="{escape(description)}">{metadata}
<link rel="icon" href="cloakspec.svg"><link rel="stylesheet" href="site.css"><script defer src="search.js"></script><script defer src="site.js"></script></head>
<body><a class="skip" href="#content">Skip to guide</a>
<header><div><a class="brand" href="index.html"><img alt="" width="34" height="34" src="cloakspec.svg">CloakSpec</a>
<span>{version}{mark}</span><a class="github" href="https://github.com/123jsen/cloakspec">GitHub</a><div class="search" hidden><input id="query" type="search" aria-label="Search guides and commands" aria-controls="hits" placeholder="Search guides">
<div id="hits" role="region" aria-label="Search results" hidden></div></div></div></header>
<div class="layout"><nav class="sections" aria-label="Guides">{nav}</nav>
<main id="content"><div class="kicker">Documentation / {escape(label)}</div>{body}
<footer>CloakSpec {version} · <a href="security.html">Trust boundaries</a> · <a href="LICENSE">Apache-2.0</a></footer></main>
{rail}</div></body></html>"""
        (out / ROUTES[src]).write_text(html)
    (out / "search.js").write_text("window.guides=" + json.dumps(index, ensure_ascii=False))
    if base:
        tree = ElementTree.Element("urlset", xmlns="http://www.sitemaps.org/schemas/sitemap/0.9")
        for url in urls:
            ElementTree.SubElement(ElementTree.SubElement(tree, "url"), "loc").text = url
        ElementTree.ElementTree(tree).write(out / "sitemap.xml", encoding="utf-8", xml_declaration=True)
        lines = ["# CloakSpec", "",
                 "> A CLI for regression testing Keycloak permissions and token claims.", "",
                 "Start with the offline quickstart. Fixtures replay observations. Trusted realm imports "
                 "with `review --realms` run Keycloak. Only an application test exercises an HTTP endpoint.", "",
                 "For a review, exit 0 means the checks passed, 1 means a regression or gap, and 2 means "
                 "the run was incomplete. Keep the approved suite, rules and baseline independent of the proposal.",
                 "", "## Guides", ""]
        lines.extend(f"- [{page[3]}]({url})  {page[4]}" for page, url in zip(PAGES, urls, strict=True))
        (out / "llms.txt").write_text("\n".join(lines) + "\n")
        (out / "robots.txt").write_text("User-agent: *\nAllow: /\nSitemap: " + base + "sitemap.xml\n")
    else:
        (out / "robots.txt").write_text("User-agent: *\nDisallow: /\n")
    verify(out, base)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--base-url", default="", help="Generate canonical URLs for an approved HTTPS root")
    options = parser.parse_args()
    build(options.destination, options.base_url)
