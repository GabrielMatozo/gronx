class Gronx < Formula
  desc "A fast, safe Rust port of gron: make JSON greppable"
  homepage "https://github.com/GabrielMatozo/gronx"
  url "https://github.com/GabrielMatozo/gronx/archive/refs/tags/v0.3.2.tar.gz"
  sha256 "9ac7560c4c151ebd2dd58dd1d2eac0019e51ce592af2296d545b0f921e496cd4"
  license "MIT"
  head "https://github.com/GabrielMatozo/gronx.git", branch: "master"

  depends_on "rust" => :build

  def install
    system "cargo", "install", *std_cargo_args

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
