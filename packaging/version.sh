#!/usr/bin/env sh
# The version of the packages: the last v* git tag, without the "v" (0.0.0 without one). The app itself shows
# `git describe` (see build.rs), which is the same on a release tag.
# Usage: packaging/version.sh
tag=$(git -C "$(dirname "$0")/.." describe --tags --match 'v[0-9]*' --abbrev=0 2>/dev/null) || tag=v0.0.0
echo "${tag#v}"
