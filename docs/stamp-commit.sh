#!/usr/bin/env bash
set -euo pipefail
sha=$1
page=docs/book/index.html
grep -q '<span class="commit"></span>' "$page"
sed -i "s|<span class=\"commit\"></span>| at <a href=\"https://github.com/byobot/byobot/commit/$sha\"><code>${sha::7}</code></a>|" "$page"
grep -q "commit/$sha\"><code>${sha::7}</code></a>.</span></p>" "$page"
