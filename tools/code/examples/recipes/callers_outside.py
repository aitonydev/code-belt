#!/usr/bin/env python3
"""The callers of a symbol outside a folder, as JSON for the next step of a script.

    callers_outside.py path#Holder.name FOLDER [--project DIR]

It writes nothing. An incomplete search prints no list.
"""

import argparse
import json
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[4] / "sdk" / "generated" / "code"))
from code_belt import CodeBelt, SelectorSymbol  # noqa: E402


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("symbol")
    parser.add_argument("folder")
    parser.add_argument("--project", default=".")
    arguments = parser.parse_args()
    file, name = arguments.symbol.split("#")
    found = CodeBelt(cwd=arguments.project).refs(target=SelectorSymbol(file=file, name=name.split(".")))
    callers = [
        {
            "file": reference.span.file,
            "line": reference.span.start.line,
            "column": reference.span.start.column,
            "caller": ".".join(reference.holder.name) if reference.holder else None,
            "text": reference.line_text,
        }
        for reference in found.references
        if reference.usage in ("call", "construct")
        and not pathlib.PurePosixPath(reference.span.file).is_relative_to(arguments.folder)
    ]
    json.dump(callers, sys.stdout, indent=2)
    print()


if __name__ == "__main__":
    main()
