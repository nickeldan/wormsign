{
    description = "BadWhiskey dev environment";

    inputs = {
        nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
        flake-utils.url = "github:numtide/flake-utils";
    };

    outputs = { self, nixpkgs, flake-utils }:
        flake-utils.lib.eachDefaultSystem (system:
            let
                pkgs = import nixpkgs { inherit system; };
            in
            {
                devShells.default = pkgs.mkShell {
                    packages = [
                        pkgs.rustup
                        pkgs.cargo-machete
                    ];

                    shellHook = ''
                        # Only hand off to $SHELL for an interactive `nix develop`. Left
                        # unconditional, this `exec` replaces the very process any
                        # non-interactive consumer of the devShell is using to capture
                        # its environment -- direnv's `use_flake` included -- so
                        # control never returns and nothing it exported survives.
                        # $DIRENV_IN_ENVRC is set only while direnv is sourcing this,
                        # so it is the signal to skip the handoff.
                        if [ -z "''${DIRENV_IN_ENVRC:-}" ] && [ -n "$SHELL" ]; then
                            exec $SHELL
                        fi
                    '';
                };
            });
}
