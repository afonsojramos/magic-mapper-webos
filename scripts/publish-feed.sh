#!/usr/bin/env bash
set -euo pipefail

tag=${1:?Supply the release tag}
index=${2:?Supply the published repo.json}
repo=${GITHUB_REPOSITORY:?Supply the GitHub owner/repository}
if [[ ! $tag =~ ^v?[0-9]+\.[0-9]+\.[0-9]+$ || ! $repo =~ ^[a-zA-Z0-9_.-]+/[a-zA-Z0-9_.-]+$ ]]; then
    echo "Invalid release tag or repository" >&2
    exit 1
fi

# Read the parent before checking latest. A competing update after this point
# makes our ordinary fast-forward push fail instead of rolling the feed back.
ref=refs/heads/feed
set --
remote=$(git ls-remote --refs origin "$ref")
if [[ -n $remote ]]; then
    parent=${remote%%[[:space:]]*}
    git fetch --no-tags --no-write-fetch-head origin "$parent"
    if [[ $(git ls-tree --name-only "$parent") != repo.json ]]; then
        echo "Expected only repo.json on feed" >&2
        exit 1
    fi
    set -- -p "$parent"
fi

latest=$(gh api "repos/$repo/releases/latest")
latest_tag=$(jq -er '.tag_name' <<<"$latest")
if [[ $latest_tag != "$tag" ]]; then
    echo "Skipping feed update for $tag because it is not the latest release"
    exit 0
fi
# GitHub can mark an older release as latest. Never downgrade an existing feed.
if [[ -n $remote ]]; then
    git show "$parent:repo.json" | jq -e --arg next "${tag#v}" '
        def numbers: split(".") | map(tonumber);
        (.packages[0].manifest.version | numbers) <= ($next | numbers)
    ' >/dev/null || {
        echo "Cannot confirm that $tag is at least as recent as the current feed" >&2
        exit 1
    }
fi
# A rerun for the same tag may have replaced its attachments.
digest=$(shasum -a 256 < "$index" | cut -d ' ' -f 1)
jq -e --arg digest "sha256:$digest" \
    'any(.assets[]; .name == "repo.json" and .digest == $digest)' <<<"$latest" >/dev/null || {
    echo "Index differs from the uploaded repo.json for $tag" >&2
    exit 1
}
jq -e --arg version "${tag#v}" --arg base "https://github.com/$repo/releases/download/$tag/" '
    (.packages | length == 1) and (.packages[0].manifest |
        .id == "com.github.afonsojramos.magicmapper" and .version == $version and
        .ipkUrl == ($base + .id + "_" + $version + "_arm.ipk"))
' "$index" >/dev/null

package=$(jq -er '.packages[0].manifest.ipkUrl | split("/") | last' "$index")
hash=$(jq -er '.packages[0].manifest.ipkHash.sha256 | select(test("^[a-f0-9]{64}$"))' "$index")
jq -e --arg name "$package" --arg digest "sha256:$hash" \
    'any(.assets[]; .name == $name and .digest == $digest)' <<<"$latest" >/dev/null || {
    echo "Package differs from the uploaded IPK for $tag" >&2
    exit 1
}

# Build a single-file tree without switching branches or touching the index.
blob=$(git hash-object -w --no-filters -- "$index")
tree=$(printf '100644 blob %s\trepo.json\n' "$blob" | git mktree)
if [[ -n $remote && $(git rev-parse "$parent^{tree}") == "$tree" ]]; then
    echo "Homebrew feed already matches $tag"
    exit 0
fi
commit=$(git commit-tree "$tree" "$@" -m "chore: publish Homebrew feed for $tag")
git push origin "$commit:$ref"
