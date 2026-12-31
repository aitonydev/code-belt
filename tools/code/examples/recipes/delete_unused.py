#!/usr/bin/env python3
"""Delete what nothing uses under a folder, until nothing more is unused.

    delete_unused.py FOLDER [--project DIR] [--apply]

Without --apply it lists what would go now and writes nothing. Where `unused` is incomplete, it
takes the names that the answer settled, leaves the undecided ones, and ends with exit code 2.
A change that ends incomplete stops it.
"""

import argparse
import json
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[4] / "sdk" / "generated" / "code"))
from code_belt import CodeBelt, Incomplete, Refused, SelectorFile, SelectorSymbol  # noqa: E402


def candidates(answer):
    """Each unused file, and each unused declaration of the other files, by the name printed."""
    files = {unused.file: SelectorFile(file=unused.file) for unused in answer.unused_files}
    for unused in answer.unused:
        file = unused.declaration.span.file
        if file not in files:
            yield f"{file}#{'.'.join(unused.name)}", SelectorSymbol(file=file, name=unused.name)
    yield from files.items()


def asked(code, folder):
    """What `unused` settled and, when its answer is incomplete, how many gaps it has."""
    try:
        return code.unused(scope=folder), 0
    except Incomplete as error:
        return error.partial, len(error.gaps)


def judged(code, found, kept):
    """What `change delete` would delete, each judged before the first write of the round."""
    ready = []
    for label, target in found:
        try:
            code.change_delete(target=target)
            ready.append((label, target))
        except Refused as error:
            kept[label] = json.dumps(error.refusal)
    return ready


def delete(code, label, target, kept):
    try:
        done = code.change_delete(target=target, apply=True).done
        print(f"deleted {label} (receipt {done.recovery.receipt})")
    except Refused as error:
        kept[label] = json.dumps(error.refusal)
    except Incomplete as error:
        if error.written:
            print(f"changed for {label}, not verified (receipt {error.partial.done.recovery.receipt})")
        raise


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("folder")
    parser.add_argument("--project", default=".")
    parser.add_argument("--apply", action="store_true")
    arguments = parser.parse_args()
    code, kept = CodeBelt(cwd=arguments.project), {}
    while True:
        answer, gaps = asked(code, arguments.folder)
        found = candidates(answer)
        ready = judged(code, [each for each in found if each[0] not in kept], kept)
        if not arguments.apply:
            for label, _ in ready:
                print(f"would delete {label}")
            break
        if not ready:
            break
        for label, target in ready:
            delete(code, label, target, kept)
    for label, reason in kept.items():
        print(f"kept {label}: {reason}")
    if gaps:
        undecided = answer.undecided or []
        for each in undecided:
            print(f"undecided {each.declaration.span.file}#{'.'.join(each.name)}")
        print(f"incomplete code-belt unused; gaps: {gaps}, declarations left undecided: {len(undecided)}", file=sys.stderr)
        sys.exit(2)


if __name__ == "__main__":
    main()
