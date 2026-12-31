# Turn a saved plan into a review screen

If a rename touches 1,143 files, where would you start? In a copy of VS Code, the busiest file needed 386 edits. We also wanted to know which places still mentioned the old name and why.

Our internal Observatory can open a saved Code Belt plan. It groups replacements and lets us inspect a location before deciding what to apply. Here is a small version of that idea you can use without the Observatory.

## Start with two callers you can check

Use a trusted, isolated checkout of [Cobra at the version used in the README](https://github.com/spf13/cobra/tree/27be41434d8149d6d08273b751ec070ad9bf6479), with Go and gopls set up. Even read operations may start build tools. Keep the resulting JSON private.

~~~sh
code-belt can-delete 'command.go#Command.findSuggestions'
~~~

Expect a negative answer. There are calls on [line 36](https://github.com/spf13/cobra/blob/27be41434d8149d6d08273b751ec070ad9bf6479/args.go#L36) and [line 61](https://github.com/spf13/cobra/blob/27be41434d8149d6d08273b751ec070ad9bf6479/args.go#L61). A rename needs to change both calls and the declaration.

~~~sh
code-belt change rename 'command.go#Command.findSuggestions' suggestNearby --json > plan.json
~~~

This command previews the change. Read the verdict before displaying counts. The following example uses jq and deliberately stops on an incomplete or refused plan. A richer interface can show partial evidence alongside the gaps.

~~~sh
jq -e '
  if .kind == "answered" and .value.effected == "planned"
  then .value.plan.edits
    | group_by(.span.file)
    | map({file: .[0].span.file, edits: length,
           lines: (map(.span.start.line) | sort)})
    | sort_by(-.edits)
  else error("Inspect the verdict and gaps before reporting totals")
  end
' plan.json
~~~

The expected result is two edits in `args.go` and one in `command.go`. The command never applies them. For a production viewer, keep the provider, scope, file changes and the plan’s separate mentions alongside the grouped edits. Show an unavailable answer explicitly. An unavailable check cannot establish that a file has no callers.

## What the same idea showed at scale

In a copy of VS Code 1.100.0 a TypeScript check identified 13,635 expected locations before the rename. The proposed and applied edits matched them. We checked all 5,395 files under the source folder. Code Belt also listed 77 lines in 34 files for inspection. A [commented call](https://github.com/microsoft/vscode/blob/19e0f9e681ecb8e5c09d8784acaa601316ca4571/src/vs/editor/common/cursor/cursor.ts#L956) explains one of them. We did not run the editor or extensions. The underlying language server could find the same locations.

## Stop a workaround from spreading

A coding agent can repeat a poor design as quickly as a good one. We use the Observatory to follow recurring changes back to the code and the design rule we meant to protect. Canon records that rule, the cost of breaking it and what would count as a repair.

Code Belt itself once checked for missed uses only in files the language server proposed editing. We fixed examples in Go and Java. The same problem remained in three other languages. Now one shared rule checks possible uses in every source file read. A regression test verifies that an unresolved use is reported, and a write stops by default.

Within the scope you give it, an agent can trace callers, make edits and run the appropriate tests. We also use a separate tool, Gates, to block changes that fail configured checks. The Observatory shows the human reviewer what happened. Neither the Observatory nor Gates is required to use Code Belt.

## From a line to a test plan

Our Observatory has a separate static scan for actions such as reading files or sending requests. In a snapshot of its own code that scan found 19 potential network sites in 13 files. We opened one file that checks for software advisories. One call asks about many packages. A second fetches one advisory.

For that file, Code Belt found two direct importers and seven candidate tests through imports. A language gap remained. The next step is to inspect which tests actually exercise a failed or slow request. An import path alone cannot tell you that.

The [Observatory](https://aitony.dev/observatory) is internal. Its interface and effects scan are separate from the Code Belt distribution. Comparing changes across projects against architectural rules is a proposal. For example, a network call in an advisory lookup makes sense. A new network call inside a price calculation might make checkout fail when a remote service is down. The team’s rule and the dependency path are what make that worth investigating.
