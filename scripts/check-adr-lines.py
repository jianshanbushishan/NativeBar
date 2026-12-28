"""ADR-0002 architecture & module size check (supersedes mechanical 300-line ADR-0001).

Checks every non-test Rust source file in the workspace (excluding inline `#[cfg(test)]` blocks
and registered static lookup tables):
  - Hard ceiling: 1,200 lines (prevents monolithic regressions while allowing cohesive deep modules).
  - Soft advisory note: > 800 lines (logged as informational, non-blocking).
  - Layering hygiene: `common/` must not depend on `winrust_ui`, and `crates/winrust-ui` must not
    launch external `notepad.exe` editors.

Run from the repository root:  python -X utf8 scripts/check-adr-lines.py
"""
from pathlib import Path
import os
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
SOFT_WARN = 800
HARD_LIMIT = 1200

TABLES = {
    'common/src/tables.rs',
}

MOD_OPEN = re.compile(r'\s*mod\s+\w+\s*\{')


def block_end(lines, start):
    depth = 0
    started = False
    i = start
    n = len(lines)
    while i < n:
        s = lines[i]
        j = 0
        while j < len(s):
            ch = s[j]
            if s.startswith('//', j):
                break
            if s.startswith('/*', j):
                nested = 1
                j += 2
                while j < len(s) and nested > 0:
                    if s.startswith('/*', j):
                        nested += 1
                        j += 2
                    elif s.startswith('*/', j):
                        nested -= 1
                        j += 2
                    else:
                        j += 1
                continue
            if ch == '"':
                k = j - 1
                hashes = 0
                while k >= 0 and s[k] == '#':
                    hashes += 1
                    k -= 1
                if k >= 0 and s[k] == 'r':
                    end = '"' + '#' * hashes
                    pos = s.find(end, j + 1)
                    while pos == -1:
                        i += 1
                        if i >= n:
                            return None
                        s = lines[i]
                        pos = s.find(end, 0)
                    j = pos + len(end)
                    continue
                j += 1
                while j < len(s):
                    if s[j] == '\\':
                        j += 2
                        continue
                    if s[j] == '"':
                        break
                    j += 1
                j += 1
                continue
            if ch == "'":
                if j + 2 < len(s) and s[j + 1] != '\\' and s[j + 2] == "'":
                    j += 3
                    continue
                if j + 3 < len(s) and s[j + 1] == '\\' and s[j + 3] == "'":
                    j += 4
                    continue
                j += 1
                continue
            if ch == '{':
                depth += 1
                started = True
            elif ch == '}':
                depth -= 1
                if started and depth == 0:
                    return i
            j += 1
        i += 1
    return None


def strip_inline_tests(text):
    lines = text.splitlines()
    kept = []
    i = 0
    n = len(lines)
    while i < n:
        if lines[i].strip() == '#[cfg(test)]':
            j = i + 1
            while j < n and (lines[j].strip() == '' or lines[j].strip().startswith('#[')):
                j += 1
            if j < n and MOD_OPEN.match(lines[j]):
                end = block_end(lines, j)
                if end is not None:
                    i = end + 1
                    continue
        kept.append(lines[i])
        i += 1
    return kept


def is_test_file(rel):
    parts = rel.split('/')
    return 'tests' in parts[:-1] or parts[-1] == 'tests.rs' or parts[-1].endswith('_tests.rs')


def main():
    errors = []
    notes = []
    files = []
    for dirpath, dirnames, filenames in os.walk(ROOT):
        dirnames[:] = [d for d in dirnames if d not in ('target', '.git', 'node_modules') and not (d == 'vendor' and Path(dirpath) == ROOT)]
        files += [Path(dirpath) / f for f in filenames if f.endswith('.rs')]
    for path in sorted(files):
        rel = path.relative_to(ROOT).as_posix()
        if rel in TABLES or is_test_file(rel):
            continue
        raw = path.read_text(encoding='utf-8')
        kept = strip_inline_tests(raw)
        count = len(kept)
        body = '\n'.join(kept)
        if count > HARD_LIMIT:
            errors.append(f'{rel}: {count} lines (ADR-0002 hard ceiling is {HARD_LIMIT})')
        elif count > SOFT_WARN:
            notes.append(f'note: {rel}: {count} lines (above {SOFT_WARN}-line deep-module advisory)')
        if rel.startswith('common/') and 'winrust_ui' in body:
            errors.append(f'{rel}: layering violation — common/ must not depend on winrust_ui')
        if rel.startswith('crates/winrust-ui/') and 'notepad.exe' in body.lower():
            errors.append(f'{rel}: layering violation — winrust-ui must not shell out to notepad.exe')
    for note in notes:
        print(note)
    for error in errors:
        print(error)
    print(f'ADR-0002: {len(errors)} violation(s) across {len(files)} Rust files')
    return bool(errors)


if __name__ == '__main__':
    sys.exit(main())
