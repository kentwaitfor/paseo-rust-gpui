#!/usr/bin/env bash
set -euo pipefail # stop early
name="world $1 ${2:-none} $(date +%s) 'inner' \"quoted\" \$plain"
NUMBER=12 other=3a; export PATH="$HOME/bin:$PATH"
if [ "$name" != '' ] && [[ $# -gt 0 ]]; then
  echo "Hello, ${name}!" | grep -v --color=auto 'x$y' > out.txt 2>&1
elif test -f "$file"; then ls -la $dir/*.txt; fi
for i in 1 2 3; do printf "%s\n" $i; done
cat <<EOF >> log
Dear $name, this is `not` code.
EOF
cat <<-'END MARK'
	text
END MARK
cat <<<"here string $x"
function greet() { local who=$1; echo `whoami` "a `date "+%Y"` b"; return 0; }
x=$((1 + 2 * y)); y=${x%.*}; z=$'a\tb'; echo $$ $? $! $0 $10 $_ "$"
echo "unclosed $(echo "nested ${deep["a b"]} (paren)" ) and
a second line" \
  -n --flag-name=value -x+1
while read -r line; do sudo rm "$line"; done < <(find . -name "*.md")
