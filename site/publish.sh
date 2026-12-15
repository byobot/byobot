#!/bin/sh
set -eu
repo=/var/lib/byobot-site/byobot.git
www=/var/lib/byobot-site/www
[ -d "$repo" ] || git clone --quiet --bare https://github.com/byobot/byobot.git "$repo"
git -C "$repo" fetch --quiet origin +main:main
commit=$(git -C "$repo" rev-parse main)
[ "$(cat "$www/current/commit" 2>/dev/null || true)" != "$commit" ] || exit 0
mkdir -p "$www"
next=$(mktemp -d "$www/build.XXXXXX")
trap 'rm -rf "$next"' EXIT
mkdir "$next/src"
git -C "$repo" archive "$commit" | tar -x -C "$next/src"
cp -RL "$next/src/site/public" "$next/home"
mdbook build "$next/src/docs" --dest-dir "$next/docs"
rm -rf "$next/src"
echo "$commit" >"$next/commit"
chmod 0755 "$next"
ln -sfn "$next" "$www/current.new"
mv -T "$www/current.new" "$www/current"
trap - EXIT
for build in "$www"/build.*; do
	[ "$build" = "$next" ] || rm -rf "$build"
done
