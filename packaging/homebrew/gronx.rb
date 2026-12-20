class Gronx < Formula
  desc "A fast, safe Rust port of gron: make JSON greppable"
  homepage "https://github.com/GabrielMatozo/gronx"
  url "https://github.com/GabrielMatozo/gronx/archive/refs/tags/v0.4.1.tar.gz"
  sha256 "0f75404a0b02706dd9fd60321db850e781723dd4bef0b39ac209e38182817111"
  license "MIT"
  head "https://github.com/GabrielMatozo/gronx.git", branch: "master"

  depends_on "rust" => :build

  def install
    system "cargo", "install", *std_cargo_args, "--features", "completions,man"

    bash_completion.install "completions/gronx.bash" => "gronx"
    zsh_completion.install "completions/_gronx"
    fish_completion.install "completions/gronx.fish"
    man1.install "man/gronx.1"

    %w[
      gronx-to-csv gronx-to-yaml gronx-to-toml
      gronx-diff gronx-validate gronx-jq
    ].each do |script|
      bin.install "scripts/#{script}"
    end
  end

  test do
    assert_match "json.a = 1;", pipe_output(bin/"gronx", '{"a":1}')
  end
end
