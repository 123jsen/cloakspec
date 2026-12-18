"""Build static CloakSpec guides with markdown-it-py 3 or 4. No web service or deployment."""
import argparse
from html import escape
from html.parser import HTMLParser
import json
from pathlib import Path
import re
import shutil
import tomllib
from urllib.parse import urlsplit
from xml.etree import ElementTree

from markdown_it import MarkdownIt

ROOT = Path(__file__).resolve().parents[2]
PAGES = [
    ("README.md", "index", "Overview", "Keycloak permission testing before you merge",
     "Catch unexpected Keycloak roles, token claims and permission changes. Install the CloakSpec CLI and try an offline regression in a clean directory."),
    ("docs/quickstart.md", "test-keycloak-permissions", "First review", "Test Keycloak permissions before merging",
     "Reproduce a refund policy regression, repair two incorrect decisions and add another subject with only the CloakSpec command line."),
    ("docs/use-cases.md", "keycloak-testing-use-cases", "Use cases", "Choose a Keycloak test",
     "Choose coverage, a single test, a before-and-after review or an API check. Try an invoice refund and an unplanned role with the bundled examples."),
    ("docs/workflows.md", "keycloak-permission-coverage", "Find missing tests", "Find missing Keycloak permission tests in CI",
     "Check users and service accounts against independent rules. Find changed Keycloak scope permissions and test whether a denied API request still modifies an invoice."),
    ("docs/permissions.md", "keycloak-authorization-services", "Policy decisions", "Regression testing for Keycloak Authorization Services",
     "Compare Keycloak resource and scope decisions across two disposable realms. See how access can change while roles stay the same."),
    ("docs/getting-started.md", "keycloak-test-realm", "Test realms", "Create a synthetic Keycloak test realm",
     "Draft checks for a client, select users and scopes, and diagnose missing configuration before starting an isolated Keycloak server."),
    ("docs/terraform.md", "terraform-keycloak-access", "Terraform plans", "Review a Terraform plan for Keycloak access changes",
     "Test whether a planned Terraform role change grants additional Keycloak access. Compare synthetic imports with the matching plan and verify rollback."),
    ("docs/ci.md", "keycloak-ci", "CI integration", "Check Keycloak claims in pull requests",
     "Use an independently reviewed baseline and a specific approval to catch a hidden grant. Handle JSON reports and incomplete CI runs."),
    ("docs/cli.md", "cli", "CLI reference", "CloakSpec CLI reference",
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


def render(source, out):
    md = MarkdownIt("commonmark", {"html": False}).enable("table")
    env = {}
    content = (ROOT / source).read_text()
    if source == "README.md":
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
        if tag in ("a", "link", "script"):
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
    if base:
        if len(ElementTree.parse(out / "sitemap.xml").getroot()) != len(PAGES):
            raise ValueError("Incomplete sitemap")
    elif (out / "sitemap.xml").exists():
        raise ValueError("Unexpected preview sitemap")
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
    for asset in ("site.css", "site.js"):
        shutil.copyfile(Path(__file__).with_name(asset), out / asset)
    index, urls = [], []
    for src, slug, label, title, description in PAGES:
        body, headings, sections = render(src, out)
        url = base + ROUTES[src]
        urls.append(url)
        metadata = (f'<link rel="canonical" href="{escape(url)}">' if base else
                    '<meta name="robots" content="noindex,nofollow">')
        nav = ""
        groups = {"README.md": "Start here", "docs/permissions.md": "Integrate",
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
<link rel="stylesheet" href="site.css"><script defer src="search.js"></script><script defer src="site.js"></script></head>
<body><a class="skip" href="#content">Skip to guide</a>
<header><div><a class="brand" href="index.html"><svg aria-hidden="true" viewBox="0 0 32 32">
<path fill="currentColor" d="M16 1 29 7v10q0 8-13 14Q3 25 3 17V7z"/>
<path d="m9 15 5 5 9-10" stroke="white" stroke-width="3" fill="none"/></svg>CloakSpec</a>
<span>{version}{mark}</span><div class="search" hidden><input id="query" type="search" aria-label="Search guides and commands" aria-controls="hits" placeholder="Search guides">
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
