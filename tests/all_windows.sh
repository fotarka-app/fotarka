#!/bin/sh
# Runs the tests that were written for the window on Windows, on Linux or macOS: sh all_windows.sh OUTPUT_FOLDER [TEST...]. Needs a screen.
# Each FAIL and SKIP is shown; test_linux_window.py and test_mac_window.py test what is different there.
mkdir -p "$1"
out=$(cd "$1" && pwd)
shift
[ $# -gt 0 ] || set -- archive backup change comfort contents corners folders hints join lists places problems progress receive rest rough search second small survey third versions view view_window window
cd "$(dirname "$0")"
for t in "$@"; do
    perl -e 'alarm shift; exec @ARGV' 400 python3 on_linux.py test_$t.py > "$out/$t.txt" 2>&1
    echo "== $t: $(grep 'passed,' "$out/$t.txt" || echo "did not end")"
    grep "^FAIL\|^SKIP\|^Traceback" "$out/$t.txt" | cut -c1-300
done
