#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Refuses a Rust file or script with no licence line, a second revision of kottonllc/kotton, a
# call in `kuid/src/pick.rs`, `kuid/src/drive.rs` or `kuid/src/outside.rs` that would open or read a
# file, or log, a call that saves a host file anywhere but in `kuid/src/host_file_save.rs`, a call that
# would log in that, in `kuid/src/line_file.rs` or in the modules that hold what a
# person types, `kuid/src/field.rs` and `kuid/src/field/words.rs`, and, in this repository's own prose, record and tracker ids, sprint numbers, dates and two history phrases. `kuid/` and `ui/` came from the reference tree and keep its references, so
# the prose rules do not read them. It matches words, not meaning.
#
# A letter in brackets keeps a pattern from matching its own line here.
set -euo pipefail
cd "$(dirname "$0")/.."

mapfile -d '' -t files < <(git ls-files -z --cached --others --exclude-standard \
    -- ':!LICENSE' ':!Cargo.lock' ':!*.ttf')
mapfile -d '' -t prose < <(git ls-files -z --cached --others --exclude-standard \
    -- ':!LICENSE' ':!Cargo.lock' ':!kuid' ':!ui')
if [ "${#files[@]}" -eq 0 ] || [ "${#prose[@]}" -eq 0 ]; then
    echo "hygiene: no files to read" >&2
    exit 1
fi

failed=0

for file in "${files[@]}"; do
    case "$file" in
        *.rs | *.sh)
            if ! head -n 2 "$file" | grep -qF 'SPDX-License-Identifier: AGPL-3.0-or-later'; then
                echo "hygiene: $file has no licence line" >&2
                failed=1
            fi
            ;;
    esac
done

revisions="$(grep -F 'github.com/kottonllc/kotton"' Cargo.toml | grep -oE 'rev = "[0-9a-f]{40}"' | sort -u | wc -l)"
if [ "$revisions" -ne 1 ]; then
    echo "hygiene: Cargo.toml names $revisions revisions of kottonllc/kotton, not one" >&2
    failed=1
fi

# refuse <what> <pattern>
refuse() {
    local what="$1" pattern="$2" status=0
    grep -nHIiE -e "$pattern" -- "${prose[@]}" || status=$?
    case "$status" in
        0) echo "hygiene: $what" >&2; failed=1 ;;
        1) ;;
        *) echo "hygiene: could not search for: $what" >&2; exit "$status" ;;
    esac
}

refuse "a record or tracker id" \
    '\b([D]EC|[T]ASK|[I]DEA|[R]FC)-[a-z0-9]|(^|[^&[:alnum:]])#[0-9]+\b|\b[R]FC[ -]?[0-9]{4}'
refuse "a sprint number" '\b[s]print [0-9]'
refuse "a date or a history note" '\b20[0-9]{2}[-/][0-9]{1,2}\b|\b[u]sed to\b|\b[p]reviously\b'

# What a person picked in the computer's file dialog goes to the daemon unread and in no log, so
# the module that has it names no call that opens, reads, or asks the disk about a file, or logs.
# The one exception is the file with a host's line, which `line_file.rs` reads. It logs nothing.
# What is typed in a field, a passphrase or a recovery word, is in no log either.
# What a person typed on a card about a drive goes there in the same way.
# The module that starts another program for a file is held to the same, but that it may start one.
logs='\b(tracing|log)::|\b(dbg|e?print(ln)?)!'
unread='\bfs\b|\bFile\b|OpenOptions|\b(open|read|write|copy|rename|remove)_(file|dir|to_string|to_end|link)|\.(read|write|metadata|symlink_metadata|canonicalize|exists|try_exists|is_file|is_dir|is_symlink)\b|\binclude_|'"$logs"

# leaves_unread <module> <pattern>
leaves_unread() {
    local module="$1" pattern="$2" status=0
    grep -nHE -e "$pattern" -- "$module" || status=$?
    case "$status" in
        0) echo "hygiene: $module names a call that reaches a person's file, or logs" >&2; failed=1 ;;
        1) ;;
        *) echo "hygiene: could not search $module" >&2; exit "$status" ;;
    esac
}

leaves_unread kuid/src/pick.rs "$unread"'|\bCommand\b'
leaves_unread kuid/src/drive.rs "$unread"'|\bCommand\b'
leaves_unread kuid/src/hosted.rs "$unread"'|\bCommand\b'
leaves_unread kuid/src/outside.rs "$unread"
leaves_unread kuid/src/line_file.rs "$logs"
leaves_unread kuid/src/host_file_save.rs "$logs"
leaves_unread kuid/src/field.rs "$logs"
leaves_unread kuid/src/field/words.rs "$logs"

# One module writes a file where a person picked the place for it. Any other names no call that
# writes one, but in its tests.
writes='\bhost_file::(write|name)\b|\bfs::(write|copy|rename)\b|\bFile::(create|create_new|options)\b|\bOpenOptions\b'
mapfile -d '' -t modules < <(git ls-files -z --cached --others --exclude-standard \
    -- 'kuid/src/*.rs' ':!kuid/src/host_file_save.rs')
for module in "${modules[@]}"; do
    # Each line outside the tests, by its number.
    found="$(awk '
        /^#\[cfg\((all\()?test[,)]/ { test = 1; next }
        test && /^(pub(\(crate\))? )?mod .*\{$/ { inside = 1 }
        !/^#\[/ { test = 0 }
        !inside { print FNR ":" $0 }
        /^}/ { inside = 0 }
    ' "$module" | grep -E -e "$writes" || true)"
    if [ -n "$found" ]; then
        echo "$found" >&2
        echo "hygiene: $module names a call that writes a file" >&2
        failed=1
    fi
done

if [ "$failed" -eq 0 ]; then
    echo "hygiene: ${#files[@]} files clean"
fi
exit "$failed"
