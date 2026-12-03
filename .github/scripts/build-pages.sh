#!/usr/bin/env bash
# Builds the documentation site (development §8.4) into target/pages/site:
#
# 1. Copies docs/ (the mdBook source) to target/pages/book-src and rewrites every relative
#    Markdown link to a repository file that is not a document of the book (sources,
#    workflows, AGENTS.md, docs/book.toml, ...) to its page on GitHub. The sources keep their
#    relative links, so they still work on GitHub.
# 2. Builds the book with mdBook into the site root.
# 3. Builds the rustdoc documentation with the same flags as CI: the public API into api/,
#    the version with private items into api-private/.
# 4. Checks every link of the book pages: relative links and links into the published site
#    must point to an existing file, and their fragment to an existing anchor.
#
# Any broken link fails the script. Run it from the development shell:
#
#     nix develop --no-update-lock-file --command .github/scripts/build-pages.sh

set -euo pipefail

# Links to repository files are rewritten to this repository on GitHub.
readonly repo_url="https://github.com/mgerhold/backseat"
readonly branch="main"
# Links to these URLs are links into the published site and are checked locally.
readonly site_url="https://mgerhold.github.io/backseat/"
# The path the site is served under (`site-url` in docs/book.toml).
readonly site_path="/backseat/"

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
readonly repo_root
readonly pages_dir="$repo_root/target/pages"
readonly stage_dir="$pages_dir/book-src"
readonly site_dir="$pages_dir/site"

# Number of problems found; the script fails at the end if it is not zero.
errors=0

# Reports a problem without stopping, so that one run lists all broken links.
report() {
    echo "error: $*" >&2
    errors=$((errors + 1))
}

# Prints the normalized form of a slash-separated path: removes `.` and empty segments and
# resolves `..` against the preceding segment. Leading `..` segments that cannot be resolved
# are kept, so a result starting with `../` points outside the starting directory.
normalize() {
    local -a segments=() parts=()
    local segment
    local IFS=/
    read -ra segments <<<"$1"
    for segment in "${segments[@]}"; do
        case "$segment" in
            "" | .) ;;
            ..)
                if [[ ${#parts[@]} -gt 0 && ${parts[-1]} != ".." ]]; then
                    unset 'parts[-1]'
                else
                    parts+=("..")
                fi
                ;;
            *) parts+=("$segment") ;;
        esac
    done
    echo "${parts[*]}"
}

# Step 1: copies the book source and rewrites the links of the copy that leave docs/.
rewrite_repository_links() {
    local file relative directory target path fragment resolved url content
    cp -R "$repo_root/docs" "$stage_dir"
    while IFS= read -r -d '' file; do
        relative="${file#"$stage_dir"/}"
        directory="$(dirname "docs/$relative")"
        content="$(<"$file")"
        # Link targets of inline links and images: `](target)` or `](target "title")`.
        while IFS= read -r target; do
            case "$target" in
                "" | "#"* | *://* | mailto:*) continue ;;
            esac
            path="${target%%#*}"
            fragment="${target:${#path}}"
            resolved="$(normalize "$directory/$path")"
            if [[ $resolved == ../* || -z $resolved ]]; then
                report "docs/$relative: link '$target' points outside the repository"
                continue
            fi
            # Links between documents (the Markdown files of docs/ except the table of contents)
            # stay relative; they are checked in the built site.
            if [[ $resolved == docs/*.md && $resolved != docs/SUMMARY.md ]]; then
                continue
            fi
            if [[ -d "$repo_root/$resolved" ]]; then
                url="$repo_url/tree/$branch/$resolved"
            elif [[ -e "$repo_root/$resolved" ]]; then
                url="$repo_url/blob/$branch/$resolved"
            else
                report "docs/$relative: link '$target' points to the missing file '$resolved'"
                continue
            fi
            content="${content//"]($target)"/"]($url$fragment)"}"
            content="${content//"]($target "/"]($url$fragment "}"
        done < <(grep -oE '\]\([^)[:space:]]+' "$file" | cut -c3- | sort -u)
        printf '%s\n' "$content" >"$file"
    done < <(find "$stage_dir" -name '*.md' -print0)
}

# Step 3: builds one rustdoc variant and copies it into the site.
build_rustdoc() {
    local destination="$1"
    shift
    # Removing the old output keeps pages of private items out of the public variant.
    rm -rf "$repo_root/target/doc"
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked "$@"
    cp -R "$repo_root/target/doc" "$site_dir/$destination"
}

# Anchors (`id` and `name` attributes) of the HTML files read so far, as "file#anchor" keys.
declare -A anchors=()
# HTML files whose anchors are in `anchors`.
declare -A anchors_loaded=()

# Succeeds if the HTML file (an absolute path) has an element with the given anchor.
has_anchor() {
    local file="$1" anchor="$2" id
    if [[ -z ${anchors_loaded[$file]:-} ]]; then
        anchors_loaded[$file]=1
        while IFS= read -r id; do
            anchors["$file#$id"]=1
        done < <(grep -oE '(id|name)="[^"]*"' "$file" | sed -E 's/^(id|name)="(.*)"$/\2/')
    fi
    [[ -n ${anchors["$file#$anchor"]:-} ]]
}

# Step 4: checks the links of one book page.
check_page() {
    local page="$1" relative base href path fragment resolved target
    relative="${page#"$site_dir"/}"
    base="$(dirname "$relative")"
    # mdBook's 404 page resolves its relative links against `<base href="/backseat/">`.
    if grep -qF "<base href=\"$site_path\">" "$page"; then
        base="."
    fi
    while IFS= read -r href; do
        href="${href//&amp;/&}"
        case "$href" in
            "$site_url"*) path="${href#"$site_url"}" ;;
            *://* | //* | mailto:* | javascript:*) continue ;;
            "$site_path"*) path="${href#"$site_path"}" ;;
            /*)
                report "$relative: link '$href' is outside the site"
                continue
                ;;
            *) path="$base/$href" ;;
        esac
        fragment=""
        if [[ $path == *"#"* ]]; then
            fragment="${path#*#}"
            path="${path%%#*}"
        fi
        # A link that is only a fragment refers to the page itself.
        if [[ $href == "#"* ]]; then
            path="$relative"
        fi
        resolved="$(normalize "$path")"
        if [[ $resolved == ../* ]]; then
            report "$relative: link '$href' is outside the site"
            continue
        fi
        target="$site_dir/$resolved"
        if [[ -d $target ]]; then
            target="$target/index.html"
        fi
        if [[ ! -f $target ]]; then
            report "$relative: link '$href' points to the missing file '${target#"$site_dir"/}'"
        elif [[ -n $fragment && $target == *.html ]] && ! has_anchor "$target" "$fragment"; then
            report "$relative: link '$href' points to the missing anchor '#$fragment'"
        fi
    done < <(grep -oE '(href|src)="[^"]*"' "$page" | sed -E 's/^(href|src)="(.*)"$/\2/' | sort -u)
}

# Checks all pages generated by mdBook. The rustdoc output is not checked here: rustdoc
# itself rejects broken intra-doc links (`-D warnings`).
check_links() {
    local page
    while IFS= read -r -d '' page; do
        check_page "$page"
    done < <(find "$site_dir" -path "$site_dir/api" -prune -o -path "$site_dir/api-private" -prune \
        -o -name '*.html' -print0)
}

main() {
    rm -rf "$pages_dir"
    mkdir -p "$pages_dir"

    rewrite_repository_links
    mdbook build "$stage_dir" --dest-dir "$site_dir"
    # mdBook copies every non-Markdown file of its source, including its configuration.
    rm -f "$site_dir/book.toml"

    build_rustdoc api-private --document-private-items
    build_rustdoc api

    check_links
    if [[ $errors -ne 0 ]]; then
        echo "The documentation site has $errors broken link(s)." >&2
        exit 1
    fi
    echo "Documentation site written to $site_dir"
}

main "$@"
