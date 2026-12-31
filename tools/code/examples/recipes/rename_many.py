#!/usr/bin/env python3
"""Rename many symbols from a list, every rename judged before the first write.

    rename_many.py LIST [--project DIR] [--apply]

LIST has one rename on a line, `path#Holder.name new_name`; blank lines and lines that start with
`#` are skipped. A new name may appear once, and may not be one of the old names. Without --apply
it lists what would change and writes nothing. An incomplete or refused answer stops it.
"""

import argparse
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[4] / "sdk" / "generated" / "code"))
from code_belt import CodeBelt, Incomplete, SelectorSymbol  # noqa: E402


def renames(text):
    """(old, target, new name) of each line, members before their holders."""
    pairs = []
    for line in text.splitlines():
        if line.strip() and not line.startswith("#"):
            old, new = line.split()
            file, name = old.split("#")
            pairs.append((old, SelectorSymbol(file=file, name=name.split(".")), new))
    # A holder renamed first would no longer select its members.
    return sorted(pairs, key=lambda pair: -len(pair[1].name))


def clashes(pairs):
    """Why the list cannot be judged as a whole: one rename would change what another meets."""
    olds = [target.name[-1] for _, target, _ in pairs]
    news = [new for _, _, new in pairs]
    listed = [old for old, _, _ in pairs]
    return (
        [f"{old} is listed twice" for old in set(listed) if listed.count(old) > 1]
        + [f"{new} is the new name of two symbols" for new in set(news) if news.count(new) > 1]
        + [f"{new} is both an old and a new name" for new in set(news) & set(olds)]
    )


def rename(code, old, target, new):
    try:
        done = code.change_rename(target=target, new_name=new, apply=True).done
        print(f"renamed {old} to {new} (receipt {done.recovery.receipt})")
    except Incomplete as error:
        if error.written:
            print(f"changed for {old}, not verified (receipt {error.partial.done.recovery.receipt})")
        raise


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("list", type=pathlib.Path)
    parser.add_argument("--project", default=".")
    parser.add_argument("--apply", action="store_true")
    arguments = parser.parse_args()
    pairs = renames(arguments.list.read_text(encoding="utf-8"))
    if problems := clashes(pairs):
        sys.exit("\n".join(problems))
    code = CodeBelt(cwd=arguments.project)
    plans = [code.change_rename(target=target, new_name=new).plan for _, target, new in pairs]
    for (old, target, new), plan in zip(pairs, plans):
        if arguments.apply:
            rename(code, old, target, new)
        else:
            files = sorted({edit.span.file for edit in plan.edits})
            print(f"would rename {old} to {new}: {len(plan.edits)} edits in {', '.join(files)}")


if __name__ == "__main__":
    main()
