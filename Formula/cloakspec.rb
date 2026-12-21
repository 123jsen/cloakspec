class Cloakspec < Formula
  desc "Regression test Keycloak permissions and token claims"
  homepage "https://github.com/123jsen/cloakspec"
  url "https://github.com/123jsen/cloakspec.git",
      tag:      "v0.9.0-rc.5",
      revision: "dc60f9e0cdd42b801faf1a89168ccec1c0eddc08"
  version "0.9.0-rc.5"
  license "Apache-2.0"

  depends_on "rust" => :build

  def install
    system "cargo", "install", *std_cargo_args
    pkgshare.install "examples", "schemas"
    doc.install "docs"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/cloakspec --version")
    system bin/"cloakspec", "init", "--example", "permissions"
    assert_match "2 of 3 cases failed", shell_output("#{bin}/cloakspec test", 1)
    project = testpath/"cloakspec-example"
    cp project/"baseline.json", project/"candidate.json"
    system bin/"cloakspec", "test"
  end
end
