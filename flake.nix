{
  description = "gronx — a fast, safe Rust port of gron: make JSON greppable";

  # Pinned to a nixos-unstable revision (rev 23bf3288d87fd6d46b0f2ef6e7050b770839f5d6)
  # for reproducible builds; the branch ref is not tracked in lock files.
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/23bf3288d87fd6d46b0f2ef6e7050b770839f5d6";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" "x86_64-darwin" "aarch64-darwin" ];
      forAllSystems = f:
        nixpkgs.lib.genAttrs systems (system: f system (import nixpkgs { inherit system; }));

      packageFor = pkgs: pkgs.rustPlatform.buildRustPackage {
        pname = "gronx";
        version = "0.4.2";
        src = self;
        cargoLock.lockFile = ./Cargo.lock;
        buildFeatures = [ "completions" "man" ];

        nativeBuildInputs = [ pkgs.installShellFiles ];

        postInstall = ''
          installShellCompletion --bash completions/gronx.bash
          installShellCompletion --zsh completions/_gronx
          installShellCompletion --fish completions/gronx.fish
          installManPage man/gronx.1
          for script in gronx-to-csv gronx-to-yaml gronx-to-toml \
            gronx-diff gronx-validate gronx-jq; do
            install -Dm755 "scripts/$script" "$out/bin/$script"
          done
        '';

        meta = {
          description = "A fast, safe Rust port of gron: make JSON greppable";
          homepage = "https://github.com/GabrielMatozo/gronx";
          license = pkgs.lib.licenses.mit;
          mainProgram = "gronx";
          platforms = pkgs.lib.platforms.unix;
        };
      };
    in {
      packages = forAllSystems (system: pkgs:
        let pkg = packageFor pkgs;
        in {
          gronx = pkg;
          default = pkg;
        });

      apps = forAllSystems (system: pkgs: {
        default = {
          type = "app";
          program = "${self.packages.${system}.default}/bin/gronx";
        };
      });

      devShells = forAllSystems (system: pkgs: {
        default = pkgs.mkShell {
          buildInputs = [ pkgs.cargo pkgs.rustc ];
        };
      });
    };
}
