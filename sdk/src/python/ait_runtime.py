"""The hand-written part of every generated Python client of an ait tool.

A call returns the complete answer and nothing else. Every other ending raises, so a script that
never looks at a verdict stops instead of reading a partial answer as a whole one. Standard library
only; Python 3.10 or later.
"""

from __future__ import annotations

import dataclasses
import json
import subprocess
import typing

_NONE = type(None)


class CallError(Exception):
    """A call that did not end with a complete answer."""


class Incomplete(CallError):
    """Part of the answer could not be examined.

    `partial` holds what was found and `gaps` what was not examined. `written` is true when the
    call changed files before it ended incomplete.
    """

    def __init__(self, message: str, partial: object, gaps: list, written: bool) -> None:
        super().__init__(message)
        self.partial = partial
        self.gaps = gaps
        self.written = written


class Refused(CallError):
    """The tool would not do what was asked; `refusal` says why. Nothing was changed."""

    def __init__(self, message: str, refusal: object) -> None:
        super().__init__(message)
        self.refusal = refusal


class Unavailable(CallError):
    """Something the operation needs is not installed; `missing` names it and how to get it."""

    def __init__(self, message: str, missing: object) -> None:
        super().__init__(message)
        self.missing = missing


class Cancelled(CallError):
    """The call was stopped before it ended."""


class ExpectationNotMet(CallError):
    """The answer is complete and does not meet the `expect` of the request; `value` holds it."""

    def __init__(self, message: str, value: object) -> None:
        super().__init__(message)
        self.value = value


class Failed(CallError):
    """The executable gave no answer of this contract: absent, of another version, or broken."""


@dataclasses.dataclass(frozen=True)
class Tool:
    """What the generator knows of one tool: its name, contract identity and exit codes."""

    name: str
    identity: str
    exit_codes: dict
    types: dict


@dataclasses.dataclass(frozen=True)
class Process:
    """Where and how each call starts the tool."""

    cwd: str | None = None
    binary: str | None = None
    env: dict | None = None
    timeout: float | None = None


def encode(value: object) -> object:
    """A request value in its wire form. A field that is None is left out."""
    if dataclasses.is_dataclass(value):
        wire = getattr(value, "_WIRE", {})
        fields = {f.name: getattr(value, f.name) for f in dataclasses.fields(value)}
        return {wire.get(name, name): encode(field) for name, field in fields.items() if field is not None}
    if isinstance(value, (list, tuple)):
        return [encode(item) for item in value]
    if isinstance(value, dict):
        return {key: encode(item) for key, item in value.items()}
    return value


class _Mismatch(Exception):
    pass


def decode(hint: object, data: object, types: dict) -> object:
    """The typed value of a wire value, or a mismatch when the value does not have that type."""
    if isinstance(hint, str):
        hint = types[hint]
    if isinstance(hint, typing.ForwardRef):
        hint = types[hint.__forward_arg__]
    if dataclasses.is_dataclass(hint):
        return _record(hint, data, types)
    origin, arguments = typing.get_origin(hint), typing.get_args(hint)
    if origin is typing.Literal:
        return _expect(data in arguments, data)
    if origin is list:
        _expect(isinstance(data, list), data)
        return [decode(arguments[0], item, types) for item in data]
    if origin is dict:
        _expect(isinstance(data, dict), data)
        return {key: decode(arguments[1], item, types) for key, item in data.items()}
    if arguments:
        return _union(arguments, data, types)
    if hint is object:
        return data
    return _expect(data is None if hint is _NONE else type(data) is hint, data)


def _expect(holds: bool, data: object) -> object:
    if not holds:
        raise _Mismatch(repr(data)[:200])
    return data


def _union(members: tuple, data: object, types: dict) -> object:
    for member in members:
        try:
            return decode(member, data, types)
        except _Mismatch:
            continue
    raise _Mismatch(repr(data)[:200])


def _record(cls: type, data: object, types: dict) -> object:
    _expect(isinstance(data, dict), data)
    names = {wire: name for name, wire in getattr(cls, "_WIRE", {}).items()}
    hints = typing.get_type_hints(cls, types)
    fields = {f.name: f for f in dataclasses.fields(cls)}
    values = {}
    for wire, item in data.items():
        name = names.get(wire, wire)
        _expect(name in fields, data)
        values[name] = decode(hints[name], item, types)
    needed = [n for n, f in fields.items() if f.default is dataclasses.MISSING]
    _expect(all(name in values for name in needed), data)
    return cls(**values)


def call(
    tool: Tool,
    process: Process,
    words: list,
    request: object,
    value_type: object,
    *,
    exit_codes: dict | None = None,
) -> object:
    """One operation in one process: the complete value, or the exception of its ending."""
    argv = [process.binary or tool.name, *words, "--request", "-", "--json", "--contract", tool.identity]
    named = f"{tool.name} {' '.join(words[:2])}".rstrip()
    try:
        finished = subprocess.run(
            argv,
            input=json.dumps(encode(request)),
            capture_output=True,
            encoding="utf-8",
            cwd=process.cwd,
            env=process.env,
            timeout=process.timeout,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        raise Failed(f"{named}: {error}") from error
    result = _result(tool, named, finished, exit_codes or {})
    return _settle(tool, named, finished.returncode, result, value_type)


def _result(tool: Tool, named: str, finished: subprocess.CompletedProcess, exit_codes: dict) -> dict:
    try:
        reply = json.loads(finished.stdout)
        identity, result = reply["contract"], reply["result"]
        kind = result["kind"]
    except (ValueError, KeyError, TypeError) as error:
        said = (finished.stderr or finished.stdout).strip()[:400]
        raise Failed(f"{named}: no contract reply (exit {finished.returncode}): {said}") from error
    if identity != tool.identity:
        raise Failed(f"{named}: the installed {tool.name} has another contract than this client")
    if finished.returncode not in exit_codes.get(kind, tool.exit_codes.get(kind, ())):
        raise Failed(f"{named}: exit {finished.returncode} does not belong to {kind}")
    return result


def _settle(tool: Tool, named: str, code: int, result: dict, value_type: object) -> object:
    kind = result["kind"]
    if kind == "refused":
        raise Refused(f"{named}: refused: {_shown(result['refusal'])}", result["refusal"])
    if kind == "unavailable":
        missing = result["missing"]
        raise Unavailable(f"{named}: unavailable: {missing['what']}; {missing['getItWith']}", missing)
    if kind == "cancelled":
        raise Cancelled(f"{named}: cancelled")
    if kind not in ("answered", "incomplete"):
        raise Failed(f"{named}: {_shown(result)}")
    try:
        value = decode(value_type, result["value"], tool.types)
    except _Mismatch as error:
        raise Failed(f"{named}: the value does not have its declared type: {error}") from error
    if kind == "incomplete":
        raise _incomplete(named, value, result)
    if code != 0:
        raise ExpectationNotMet(f"{named}: the expectation is not met", value)
    return value


def _incomplete(named: str, value: object, result: dict) -> Incomplete:
    gaps = result["coverage"]["gaps"]
    written = result["value"].get("effected") == "applied" if isinstance(result["value"], dict) else False
    state = "; the files WERE changed" if written else ""
    listed = "".join(f"\n  {_shown(gap)}" for gap in gaps[:5])
    more = f"\n  and {len(gaps) - 5} more" if len(gaps) > 5 else ""
    message = f"{named}: incomplete, {len(gaps)} gaps{state}; read e.partial and e.gaps:{listed}{more}"
    return Incomplete(message, value, gaps, written)


def _shown(wire: object) -> str:
    return json.dumps(wire, ensure_ascii=False)[:400]
