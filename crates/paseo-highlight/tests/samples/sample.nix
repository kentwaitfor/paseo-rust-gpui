# A comment
/* Another
   comment */
{ pkgs ? import <nixpkgs> { }, lib, config, stdenv, ... } @ args:
let
  inherit (lib) mkIf mkOption; inherit pkgs;
  version = "1.0.${toString minor}-\"x\" \${not} $$ $x \n"; minor = 5; ratio = 1.5e3; yes = true && !false || null -> or;
  name.sub."quoted ${"attr"}".${dynamic} = ./path/file.nix; home = ~/config; root = /etc/nixos; url = https://example.com/a?b=c;
  script = ''
    echo "Hello ''${escaped} ${pkgs.hello}/bin" ''' three '' + ''
    $ $$ \ 'single' ''\n $${x}
  '';
  f = x: y: { a, b ? 2 }: x + y * a - b / 2 ++ [ 1 (f 2) "three" ];
in
with lib; assert version != ""; rec {
  a = if x == 1 then "one" else if x <= 2 && y >= 3 then { } else [ ];
  b = args.x or "default"; c = args ? y; d = { x = 1; } // { y = -2; }; e = <nixpkgs/lib>;
  buildInputs = with pkgs; [ gcc (python3.withPackages (ps: [ ps.numpy ])) ];
  meta = { description = "An example"; license = lib.licenses.mit; é = 1; };
  open = "open ${a
}
