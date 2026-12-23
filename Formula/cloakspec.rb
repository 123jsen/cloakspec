class Cloakspec < Formula
  desc "Regression test Keycloak permissions and token claims"
  homepage "https://github.com/123jsen/cloakspec"
  url "https://github.com/123jsen/cloakspec.git",
      tag:      "v1.0.1",
      revision: "b582d67e36c74edb77e6edf8dd1b675ca63c0418"
  version "1.0.1"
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
