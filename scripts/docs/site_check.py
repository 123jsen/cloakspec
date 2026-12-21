"""Offline smoke tests. Requires Playwright and a local Chrome, in a disposable profile."""
from pathlib import Path
import shutil
import sys
from tempfile import TemporaryDirectory
from playwright.sync_api import sync_playwright


def check_queries(page):
    # Search as a user copying a flag, a command, or an error into the guide.
    coverage = "keycloak-permission-coverage.html#"
    preview = coverage + "preview-the-expected-posts-before-running-a-service"
    login = coverage + "test-the-actual-login-and-application"
    doctor = "keycloak-test-realm.html#start-from-an-invented-realm"
    cases = {
        "exercise --app-only --dry-run": preview,
        "dry run": preview,
        "snapshot --inventory": coverage + "discover-and-compare-decisions",
        "how do I test a denied POST": coverage + "test-a-denied-post-for-side-effects",
        "Keycloak database upgrade": "keycloak-database-upgrade.html",
        "argocd groups": "keycloak-argocd-groups.html",
        "Argo CD ID token": "keycloak-argocd-groups.html",
        "Grafana Team Sync": "keycloak-grafana-team-sync.html",
        "HTTP authorization": "keycloak-http-authorization.html",
        "integration recipes": "keycloak-integration-recipes.html",
        "--json-errors": "keycloak-ci.html#read-a-review-in-ci",
        "quickstart": "test-keycloak-permissions.html",
        "benchmarks": "benchmarks.html",
        "directory sync": "test-keycloak-permissions.html",
        "realm imports": "cli.html#choose-fixtures-or-realm-imports",
        "--realm": "cli.html#choose-fixtures-or-realm-imports",
        "--realms": "index.html#review-a-keycloak-realm-change",
        "GitHub Actions": "keycloak-ci.html#use-the-github-action",
        "Homebrew": "index.html#homebrew",
        "Terraform plan": "terraform-keycloak-access.html",
        "--guided": doctor, "realm doctor": doctor,
        "PKCE": login, "refresh token": login,
        "kc-admin-api": "compatibility.html#configure-kc-admin-api-for-a-test-client",
        "JUnit": "cli.html#read-json-and-junit-reports",
        "exit 2": "cli.html#exit-codes-0-1-and-2",
    }
    query = page.locator("#query")
    links = page.locator("#hits a")
    for term, target in cases.items():
        query.fill(term)
        first = links.first.get_attribute("href", timeout=1000)
        assert first == target, (term, target, first)
        assert 1 <= links.count() <= 8
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    query.fill("--unknown-flag")
    assert links.count() == 0
    query.fill("test")
    assert links.count() > 1
    for key, expected in [("ArrowDown", 0), ("ArrowDown", 1), ("ArrowUp", 0)]:
        page.keyboard.press(key)
        assert links.nth(expected).evaluate("a => a === document.activeElement")
    page.keyboard.press("Escape")
    assert query.evaluate("a => a === document.activeElement")
    assert not page.locator("#hits").is_visible()
    query.fill("exercise --app-only --dry-run")
    page.keyboard.press("Enter")
    page.wait_for_url("**/" + preview, timeout=5000)
    page.wait_for_function("""() => {
        const y = document.querySelector(location.hash).getBoundingClientRect().top;
        return y >= document.querySelector("header").getBoundingClientRect().bottom && y < innerHeight;
    }""", timeout=3000)
    print(f"PASS {len(cases)} first search results, unknown flag, keyboard selection and deep link")


def check(folder):
    errors, external = [], []
    with TemporaryDirectory(prefix="docs-browser-", dir=folder.parent) as profile, sync_playwright() as playwright:
        context = playwright.chromium.launch_persistent_context(
            user_data_dir=profile, offline=True, executable_path=shutil.which("google-chrome"),
            chromium_sandbox=True, headless=True,
            args=["--disable-background-networking", "--disable-gpu", "--renderer-process-limit=2"])
        page = context.new_page()
        page.on("pageerror", lambda err: errors.append(str(err)))
        page.on("request", lambda req: external.append(req.url) if not req.url.startswith("file:") else None)
        pages = sorted(folder.glob("*.html"))
        for width in (320, 390, 768, 1366):
            page.set_viewport_size({"width": width, "height": 844})
            for name in pages:
                page.goto(name.as_uri())
                assert page.locator("h1").count() == 1 and page.locator("h1").is_visible()
                assert page.locator("#query").is_visible() and page.locator("[aria-current]").count() == 1
                assert page.evaluate("document.documentElement.scrollWidth <= innerWidth"), (width, name)
            page.goto((folder / "index.html").as_uri())
            assert page.locator("main pre").first.evaluate("e => e.querySelector('code').scrollWidth <= e.querySelector('code').clientWidth")
            assert page.locator('a[href="directory-sync.zip"]').count() >= 1
            assert page.locator(".brand img").evaluate("e => e.naturalWidth > 0")
            check_queries(page)
            page.locator("#query").fill("missing tests")
            page.keyboard.press("ArrowDown")
            assert page.locator("#hits a:focus").count() == 1
            page.keyboard.press("Enter")
            page.wait_for_url("**/keycloak-permission-coverage.html", timeout=5000)
            page.locator("#query").fill("unknownxxxx")
            assert "No matches" in page.locator("#hits").inner_text()
            page.keyboard.press("Escape")
            assert not page.locator("#hits").is_visible()
            page.locator("pre button").first.click()
            page.wait_for_function('document.querySelector("pre button").textContent !== "Copy"', timeout=2500)
            print(f"PASS {len(pages)} guides at {width}px, search, keyboard, empty result, escape and copy")
            page.goto((folder / "examples/terminal.html").as_uri())
            assert page.locator("#guide").get_attribute("href") == "../test-keycloak-permissions.html"
            assert page.locator("article:visible").count() == 1
            page.locator("#play").click()
            assert page.locator("#play").inner_text() == "Pause"
            page.locator("#play").click()
            for index in range(4):
                if index:
                    page.keyboard.press("ArrowRight")
                assert page.locator("article:visible h2").inner_text().startswith(str(index + 1))
                assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
            assert page.locator("#play").inner_text() == "Replay"
            page.locator("#prev").click()
            assert page.locator("output").inner_text() == "3 / 4"
            page.locator("nav button").first.click()
            assert page.locator("output").inner_text() == "1 / 4"
            print(f"PASS offline terminal replay at {width}px")
        assert not errors and not external, (errors, external)
        context.close()


if __name__ == "__main__":
    if not __debug__:
        sys.exit("Enable assertions")
    check(Path(sys.argv[1]).resolve())
