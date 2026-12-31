#!/usr/bin/env python3
"""Check possible callers against incoming calls and print one missing call site.

check_callers.py path#Name path#Caller [path#Caller ...] [--project DIR]
"""

import argparse
import json
import pathlib
import sys
from collections.abc import Callable
from typing import Literal, TypeVar

sys.path.insert(
    0, str(pathlib.Path(__file__).resolve().parents[4] / "sdk" / "generated" / "code")
)
from code_belt import (
    CodeBelt,
    Incomplete,
    RefsAnswer,
    SelectorSymbol,
    Span,
    UsedSymbol,
    UsedSymbolWorkspace,
    UsedSymbolWorkspaceTarget,
    UsesAnswer,
)

Value = TypeVar("Value")
Site = tuple[str, int, int]


def select(text: str) -> SelectorSymbol:
    file, _, name = text.partition("#")
    if not file or not name or "#" in name:
        raise ValueError(f"give a symbol as path#Name: {text}")
    return SelectorSymbol(file=file, name=name.split("."))


def scoped(
    question: Literal["refs", "uses"],
    selector: str,
    call: Callable[[], Value],
) -> tuple[Value, None] | tuple[None, dict[str, object]]:
    try:
        return call(), None
    except Incomplete as error:
        return None, {
            "question": question,
            "selector": selector,
            "kind": "incomplete",
            "gaps": error.gaps,
        }


def site(span: Span) -> Site:
    return span.file, span.start.line, span.start.column


def target_match(
    targets: list[UsedSymbol], declarations: set[Site]
) -> Literal["matches", "other", "unresolved"]:
    if not targets or any(
        isinstance(target, UsedSymbolWorkspaceTarget) for target in targets
    ):
        return "unresolved"
    matches = any(
        site(declaration.span) in declarations
        for target in targets
        if isinstance(target, UsedSymbolWorkspace)
        for declaration in target.symbol.declarations
    )
    if not matches:
        return "other"
    return "matches" if len(targets) == 1 else "unresolved"


def unlisted_calls(
    outgoing: UsesAnswer, declarations: set[Site], listed: set[Site]
) -> tuple[list[Site], Site | None]:
    missing: list[Site] = []
    unresolved = None
    for use in outgoing.uses:
        coordinate = site(use.reference.span)
        if coordinate in listed:
            continue
        target = target_match(use.targets, declarations)
        if target == "matches":
            missing.append(coordinate)
        elif target == "unresolved" and unresolved is None:
            unresolved = coordinate
    return missing, unresolved


def coordinates(coordinate: Site) -> dict[str, str | int]:
    file, line, column = coordinate
    return {"file": file, "line": line, "column": column}


def uses_at(
    client: CodeBelt, caller: str, snapshot: str
) -> UsesAnswer | dict[str, object]:
    outgoing, gap = scoped(
        "uses", caller, lambda: client.uses(target=select(caller), usage="call")
    )
    if gap is not None:
        return gap
    if not isinstance(outgoing, UsesAnswer):
        raise TypeError(f"expected a symbol answer for {caller}")
    if outgoing.snapshot != snapshot:
        return {
            "question": "uses",
            "selector": caller,
            "kind": "snapshot_changed",
            "snapshot": outgoing.snapshot,
        }
    return outgoing


def compare(
    client: CodeBelt, incoming: RefsAnswer, callers: list[str]
) -> dict[str, object]:
    declarations = {
        site(declaration.span) for declaration in incoming.symbol.declarations
    }
    listed = {site(reference.span) for reference in incoming.references}
    missing: dict[Site, str] = {}
    gaps: list[dict[str, object]] = []
    checked_callers = 0
    for caller in callers:
        outgoing = uses_at(client, caller, incoming.snapshot)
        if isinstance(outgoing, dict):
            gaps.append(outgoing)
            continue
        checked_callers += 1
        absent, unresolved = unlisted_calls(outgoing, declarations, listed)
        if unresolved is not None:
            gaps.append(
                {
                    "question": "uses",
                    "selector": caller,
                    "kind": "unresolved_target",
                    **coordinates(unresolved),
                }
            )
        missing.update((coordinate, caller) for coordinate in absent)
    first = next(iter(missing), None)
    witness = (
        None if first is None else {"caller": missing[first], **coordinates(first)}
    )
    return {
        "checkedCallers": checked_callers,
        "gaps": gaps,
        "missingCalls": len(missing),
        "firstMissingCall": witness,
    }


def check_callers(
    client: CodeBelt, target: str, callers: list[str]
) -> dict[str, object]:
    scope = {"target": target, "callers": callers}
    incoming, gap = scoped(
        "refs", target, lambda: client.refs(target=select(target), usage="call")
    )
    if gap is not None:
        return {
            **scope,
            "status": "inconclusive",
            "snapshot": None,
            "checkedCallers": 0,
            "incomingCalls": None,
            "missingCalls": None,
            "firstMissingCall": None,
            "gaps": [gap],
        }
    if not isinstance(incoming, RefsAnswer):
        raise TypeError(f"expected a symbol answer for {target}")
    compared = compare(client, incoming, callers)
    status = (
        "contradicted"
        if compared["missingCalls"]
        else "inconclusive"
        if compared["gaps"]
        else "no_contradiction_seen"
    )
    return {
        **scope,
        "status": status,
        "snapshot": incoming.snapshot,
        "incomingCalls": len(incoming.references),
        **compared,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target")
    parser.add_argument("callers", nargs="+")
    parser.add_argument("--project", default=".")
    args = parser.parse_args()
    report = check_callers(
        CodeBelt(cwd=args.project), args.target, list(dict.fromkeys(args.callers))
    )
    print(json.dumps(report, separators=(",", ":")))
    if report["gaps"]:
        return 2
    return 1 if report["status"] == "contradicted" else 0


if __name__ == "__main__":
    sys.exit(main())
