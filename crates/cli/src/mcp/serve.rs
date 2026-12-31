//! `<tool> serve`: the operations of a tool over JSON-RPC 2.0 and the tool-server protocol (MCP),
//! one message on each line of standard input and standard output.
//!
//! The server holds no behaviour of its own. A tool registers each operation of its contract with
//! [`Served::op`] and the function that its command line calls after it has built the request.
//! The list of tools, each description and each hint is made from the declaration
//! ([`ait_core::Operation`]) and the input schema from the contract ([`ait_core::Contract`]), so
//! no sentence or property is written twice. An operation that changes something is listed and
//! answered only when the server was started with `--allow-changes`.
//!
//! A malformed message gets a JSON-RPC error and the server reads the next one. A closed input
//! ends the server: [`serve`] returns, and the tool drops what it holds, its children included. A
//! read error of the input ends it with an error, and the exit status says so.
//!
//! MCP 2025-11-25 annotations are explicit so clients do not fall back on defaults.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{BufRead, Write};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use ait_core::{Contract, Effect, Operation, OutcomeKind, Properties};
use clap::{Arg, ArgAction, ArgMatches, Command, Parser};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::{Call, Cancellation, Executable, Settled};

/// The protocol version that this server speaks, and answers when a client asks for another.
const PROTOCOL_VERSION: &str = "2025-11-25";

/// The option of `serve` that lists and answers the operations that change something.
const ALLOW_CHANGES: &str = "allow-changes";
const STRUCTURED: &str = "structured";
const OPERATIONS: &str = "operations";

/// The JSON-RPC 2.0 error codes that this server sends.
const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

/// How long the server waits for a line before it looks at the signals again.
const SIGNAL_CHECK: Duration = Duration::from_millis(50);

/// The most cancellations of requests that have not started that the server remembers.
const EARLY_CANCELLATIONS: usize = 64;

type Answer<'t> = Box<dyn FnMut(&Call, Value) -> Result<Settled, String> + 't>;

/// One operation as the server knows it: its tool entry, and the function that answers it.
struct Entry<'t> {
    tool: Value,
    changes: bool,
    answer: Answer<'t>,
}

/// Answers the words of one command line: the settled outcome, or why the words are no
/// command. The flag says whether the server answers commands that change something.
type Speak<'t> = Box<dyn FnMut(&Call, &[String], bool) -> Result<Settled, clap::Error> + 't>;

/// The command line of the tool as one MCP tool: a model spells a call as it would in a shell,
/// so the list of tools costs one short entry, not one schema for each operation.
struct Spoken<'t> {
    name: &'static str,
    description: &'static str,
    speak: Speak<'t>,
}

/// The operations that a tool serves, each with the function that its command line calls.
pub struct Served<'t> {
    name: String,
    version: String,
    /// The contract identity of the tool, which `contract/id` answers.
    identity: String,
    requests: Map<String, Value>,
    definitions: Map<String, Value>,
    operations: BTreeMap<&'static str, Entry<'t>>,
    /// Whether `tools/call` answers with the outcome as JSON and as structured content. Left
    /// off, it answers with the text that the command line prints, which is what a model reads.
    structured: bool,
    spoken: Option<Spoken<'t>>,
    /// What `initialize` tells a model about the server as a whole: when to reach for it.
    instructions: Option<&'static str>,
    /// Whether `tools/list` holds one typed tool for each operation beside a spoken command.
    typed: bool,
}

impl std::fmt::Debug for Served<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Served")
            .field("name", &self.name)
            .field("operations", &self.operations.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

/// The part of `operations.json` that the server reads.
#[derive(Deserialize)]
struct List {
    tool: String,
    identity: String,
    operations: Vec<Listed>,
}

#[derive(Deserialize)]
struct Listed {
    key: String,
    request: String,
}

/// The part of `schema.json` that the server reads: every definition.
#[derive(Deserialize)]
struct Schema {
    #[serde(rename = "$defs", default)]
    definitions: Map<String, Value>,
}

/// The methods that `serve` answers itself. A method that is none of these and is not a
/// notification or a cancellation is the key of an operation, so no operation may have one of
/// these keys (`contract/id` is how a typed caller detects a stale executable).
const RESERVED: [&str; 5] = [
    "initialize",
    "ping",
    "tools/list",
    "tools/call",
    "contract/id",
];

/// A JSON-RPC error: its code and its message.
struct Fault(i64, String);

impl<'t> Served<'t> {
    /// Starts the served operations of one contract, with none registered yet. `version` is the
    /// version that the server names in its answer to `initialize`.
    ///
    /// # Panics
    ///
    /// When the contract's own files are not JSON, which `Contract` never writes.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "Contract writes both files with serde_json from JSON values"
    )]
    pub fn new(contract: &Contract, version: &str) -> Self {
        let list: List = serde_json::from_str(contract.operations()).expect("the operation list is JSON");
        let schema: Schema = serde_json::from_str(contract.schema()).expect("the schema is JSON");
        Self {
            name: list.tool,
            version: version.to_owned(),
            identity: list.identity,
            requests: list
                .operations
                .into_iter()
                .map(|listed| (listed.key, Value::String(listed.request)))
                .collect(),
            definitions: schema.definitions,
            operations: BTreeMap::new(),
            structured: false,
            spoken: None,
            instructions: None,
            typed: false,
        }
    }

    /// Serves the operation that `O` declares. `answer` is the function that the command line
    /// calls with the request it built, so a served call takes the same path.
    ///
    /// # Panics
    ///
    /// When the contract holds no operation with the key of `O`, or `O` is registered twice.
    #[must_use]
    pub fn op<O: Operation + 't>(self, mut answer: impl FnMut(&Call, O) -> Settled + 't) -> Self {
        self.entry(
            O::KEY,
            O::QUESTION,
            O::PROPERTIES,
            Box::new(move |call, params| {
                let request =
                    serde_json::from_value::<O>(params).map_err(|error| format!("the request of {}: {error}", O::KEY))?;
                Ok(call.guarded(O::COMMAND, || answer(call, request)))
            }),
        )
    }

    /// Serves the operation `key`, whose question and properties are those of its declaration,
    /// with `answer`, which reads its request from the parameters of a call.
    ///
    /// # Panics
    ///
    /// When the contract holds no operation `key`, or `key` is registered twice.
    fn entry(mut self, key: &'static str, question: &'static str, properties: Properties, answer: Answer<'t>) -> Self {
        let input = self
            .requests
            .get(key)
            .and_then(Value::as_str)
            .and_then(|request| self.definitions.get(request))
            .cloned();
        assert!(
            !RESERVED.contains(&key) && !key.starts_with("notifications/") && !key.starts_with("$/"),
            "{key} is a reserved method of the JSON-RPC surface and names no operation"
        );
        assert!(input.is_some(), "the contract has no operation {key}");
        let mut input = input.unwrap_or_default();
        let annotations: Map<String, Value> = ["title", "description"]
            .into_iter()
            .filter_map(|key| input.get(key).map(|value| (key.to_owned(), value.clone())))
            .collect();
        let mut aliases = std::collections::BTreeSet::new();
        while let Some(name) = input
            .get("$ref")
            .and_then(Value::as_str)
            .and_then(|reference| reference.strip_prefix("#/$defs/"))
        {
            assert!(aliases.insert(name.to_owned()), "cyclic request root alias");
            input = self.definitions.get(name).cloned().unwrap_or_default();
        }
        let reached = reached(&self.definitions, &input);
        if let Value::Object(fields) = &mut input {
            // Expose the object's required fields at the MCP root while retaining every
            // reached directional definition and the native request's name/description.
            fields.extend(annotations);
            fields.insert("type".to_owned(), Value::String("object".to_owned()));
            if !reached.is_empty() {
                fields.insert("$defs".to_owned(), Value::Object(reached));
            }
        }
        let mut tool = json!({
            "name": key,
            "description": question,
            "inputSchema": input,
            "annotations": hints(properties),
        });
        tool.sort_all_objects();
        let served = Entry { tool, changes: properties.effect() != Effect::Read, answer };
        let earlier = self.operations.insert(key, served);
        assert!(earlier.is_none(), "{key} is served twice");
        self
    }

    /// Serves the tool's command line as the one MCP tool `name`: `speak` answers the words
    /// after the program name. `tools/list` then holds this tool alone, unless the server was
    /// started with `--operations`.
    #[must_use]
    pub fn command(
        mut self,
        name: &'static str,
        description: &'static str,
        speak: impl FnMut(&Call, &[String], bool) -> Result<Settled, clap::Error> + 't,
    ) -> Self {
        self.spoken = Some(Spoken { name, description, speak: Box::new(speak) });
        self
    }

    /// Tells a client, in the answer to `initialize`, when a model should use this server.
    #[must_use]
    pub const fn instructions(mut self, instructions: &'static str) -> Self {
        self.instructions = Some(instructions);
        self
    }

    /// The entry of the spoken command. Its hints follow what the server may change.
    fn spoken_tool(spoken: &Spoken<'_>, allow_changes: bool) -> Value {
        json!({
            "name": spoken.name,
            "description": spoken.description,
            "inputSchema": {
                "type": "object",
                "properties": { "args": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "The words after the program name, one for each item, as in a shell.",
                } },
                "required": ["args"],
            },
            "annotations": {
                "readOnlyHint": !allow_changes,
                "destructiveHint": allow_changes,
                "idempotentHint": false,
                "openWorldHint": false,
            },
        })
    }

    /// The tool entries that a client sees: the spoken command alone when the tool has one,
    /// and otherwise, or beside it under `--operations`, each operation in the order of its key.
    fn tools(&self, allow_changes: bool) -> Vec<Value> {
        let spoken = self
            .spoken
            .as_ref()
            .map(|spoken| Self::spoken_tool(spoken, allow_changes));
        if spoken.is_some() && !self.typed {
            return spoken.into_iter().collect();
        }
        spoken
            .into_iter()
            .chain(self.typed_tools(allow_changes))
            .collect()
    }

    fn typed_tools(&self, allow_changes: bool) -> impl Iterator<Item = Value> + '_ {
        self.operations
            .values()
            .filter(move |served| allow_changes || !served.changes)
            .map(|served| served.tool.clone())
    }

    /// Answers a call of the spoken command, or `None` when `name` is not it. Help is an
    /// answer; any other reading error is a result that the caller can correct.
    fn speak(&mut self, name: &str, arguments: &Value, call: &Call, allow: bool) -> Option<Value> {
        let spoken = self.spoken.as_mut().filter(|spoken| spoken.name == name)?;
        let words: Option<Vec<String>> = arguments
            .get("args")
            .and_then(|args| serde_json::from_value(args.clone()).ok());
        let Some(words) = words else {
            return Some(told(
                "`args` is a list of words, for example [\"--help\"]",
                true,
            ));
        };
        Some(match (spoken.speak)(call, &words, allow) {
            Ok(settled) => told(settled.output(), !answers(settled.kind)),
            Err(error) => told(error.render().to_string().trim_end(), error.use_stderr()),
        })
    }

    /// Answers one operation with its outcome in the wire form of the contract.
    fn call(&mut self, key: &str, params: Value, call: &Call, allow: bool) -> Result<Value, Fault> {
        let settled = self.settle(key, params, call, allow)?;
        let mut value: Value = serde_json::from_str(settled.output())
            .map_err(|error| Fault(INVALID_PARAMS, format!("the outcome is not JSON: {error}")))?;
        value.sort_all_objects();
        Ok(value)
    }

    /// Runs one operation to its ending, or says why it is not served.
    fn settle(&mut self, key: &str, params: Value, call: &Call, allow: bool) -> Result<Settled, Fault> {
        let served = self
            .operations
            .get_mut(key)
            .filter(|served| allow || !served.changes);
        let Some(served) = served else {
            return Err(Fault(
                METHOD_NOT_FOUND,
                format!("no operation {key} is served"),
            ));
        };
        (served.answer)(call, params).map_err(|error| Fault(INVALID_PARAMS, error))
    }
}

/// The definitions that `schema` names, and the ones that they name in turn.
fn reached(definitions: &Map<String, Value>, schema: &Value) -> Map<String, Value> {
    let mut reached = Map::new();
    let mut waiting = vec![schema];
    while let Some(next) = waiting.pop() {
        let named = next
            .get("$ref")
            .and_then(Value::as_str)
            .and_then(|reference| reference.strip_prefix("#/$defs/"))
            .and_then(|name| definitions.get_key_value(name));
        if let Some((name, definition)) = named
            && !reached.contains_key(name)
        {
            reached.insert(name.clone(), definition.clone());
            waiting.push(definition);
        }
        waiting.extend(next.as_object().into_iter().flat_map(Map::values));
        waiting.extend(next.as_array().into_iter().flatten());
    }
    reached
}

/// The MCP hints of an operation, each from its own property of the declaration.
fn hints(properties: Properties) -> Value {
    json!({
        "readOnlyHint": properties.effect() == Effect::Read,
        "destructiveHint": properties.is_destructive(),
        "idempotentHint": properties.is_idempotent(),
        "openWorldHint": properties.is_open_world(),
    })
}

/// One server session over `input` and `output`, until `input` ends.
struct Session<'s, 't> {
    served: &'s mut Served<'t>,
    allow_changes: bool,
    /// The call of every request. Its cancellation is set by a signal, by a cancellation of the
    /// request in progress, and by a closed input.
    call: Call,
    /// A signal to the server: it ends the server, not only the call in progress.
    signals: Cancellation,
    requests: Arc<Mutex<Requests>>,
}

/// What the reader of the input and the request in progress share.
#[derive(Default)]
struct Requests {
    /// The id of the request in progress.
    running: Option<Value>,
    /// Requests that were cancelled before they started.
    early: Vec<Value>,
}

impl Requests {
    /// A client cancelled the request `id`: the one in progress, or one that waits.
    fn cancel(&mut self, id: Value, call: &Cancellation) {
        if self.running.as_ref() == Some(&id) {
            call.cancel();
        } else if self.early.len() < EARLY_CANCELLATIONS {
            self.early.push(id);
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The id of the request that a line cancels: MCP's `notifications/cancelled` names it
/// `requestId`, and the JSON-RPC convention of `$/cancelRequest` names it `id`.
fn cancelled(line: &str) -> Option<Value> {
    if !line.contains("cancel") {
        return None;
    }
    let message: Value = serde_json::from_str(line).ok()?;
    let params = message.get("params")?;
    match message.get("method")?.as_str()? {
        "notifications/cancelled" => params.get("requestId").cloned(),
        "$/cancelRequest" => params.get("id").cloned(),
        _ => None,
    }
}

/// Reads the input on a thread of its own, so that a cancellation reaches the request in
/// progress. Every other line goes to the server in its order. A closed input ends the server
/// after the requests that were read: a client that writes its requests and closes its end, as
/// a shell pipe does, still gets every answer. A read error reaches the server in the same order,
/// and ends it with an error.
fn read(
    input: impl BufRead + Send + 'static,
    requests: Arc<Mutex<Requests>>,
    call: Cancellation,
) -> std::io::Result<mpsc::Receiver<std::io::Result<String>>> {
    let (sender, lines) = mpsc::channel();
    let reader = move || {
        for line in input.lines() {
            let line = match line {
                Ok(line) => line,
                Err(error) => {
                    // The receiver is gone only once the server has ended: nobody is left to tell.
                    let _ = sender.send(Err(std::io::Error::other(format!(
                        "cannot read standard input: {error}"
                    ))));
                    return;
                }
            };
            if let Some(id) = cancelled(&line) {
                lock(&requests).cancel(id, &call);
            } else if sender.send(Ok(line)).is_err() {
                return;
            }
        }
    };
    std::thread::Builder::new()
        .name("serve-input".to_owned())
        .spawn(reader)
        .map_err(|error| {
            std::io::Error::other(format!(
                "cannot start the thread that reads standard input: {error}"
            ))
        })?;
    Ok(lines)
}

impl Session<'_, '_> {
    /// Marks the request `id` as the one in progress, cancelled at once when the client already
    /// cancelled it.
    fn start(&self, id: Option<&Value>) {
        let mut requests = lock(&self.requests);
        if let Some(id) = id
            && let Some(early) = requests.early.iter().position(|early| early == id)
        {
            requests.early.swap_remove(early);
            self.call.cancelled().cancel();
        }
        requests.running = id.cloned();
    }

    /// Ends the request in progress. Its cancellation is cleared for the next one, unless a
    /// signal set it: then the server ends.
    fn end(&self) {
        // From here a cancellation of this request is one of a request that waits, so it can no
        // longer set the cancellation that is cleared below.
        lock(&self.requests).running = None;
        if !self.signals.is_cancelled() {
            self.call.cancelled().clear();
        }
    }

    /// The answer to one line, or `None` for a notification.
    fn line(&mut self, line: &str) -> Option<Value> {
        let message: Value = match serde_json::from_str(line) {
            Ok(message) => message,
            Err(error) => {
                return Some(failure(
                    &Value::Null,
                    &Fault(PARSE_ERROR, error.to_string()),
                ));
            }
        };
        let id = message.get("id").cloned();
        let method = message.get("method").and_then(Value::as_str);
        let (Some(method), true) = (
            method,
            message.get("jsonrpc").and_then(Value::as_str) == Some("2.0"),
        ) else {
            let fault = Fault(INVALID_REQUEST, "not a JSON-RPC 2.0 request".to_owned());
            return Some(failure(&id.unwrap_or(Value::Null), &fault));
        };
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        self.start(id.as_ref());
        let result = self.method(method, params);
        self.end();
        let id = id?;
        Some(match result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(fault) => failure(&id, &fault),
        })
    }

    fn method(&mut self, method: &str, params: Value) -> Result<Value, Fault> {
        match method {
            "tools/call" => self.tool_call(&params),
            key => self.protocol_answer(key).map_or_else(
                || {
                    self.served
                        .call(key, params, &self.call, self.allow_changes)
                },
                Ok,
            ),
        }
    }

    fn initialize(&self) -> Value {
        let mut answer = Map::new();
        answer.insert("protocolVersion".to_owned(), json!(PROTOCOL_VERSION));
        answer.insert(
            "capabilities".to_owned(),
            json!({ "tools": { "listChanged": false } }),
        );
        answer.insert(
            "serverInfo".to_owned(),
            json!({ "name": self.served.name, "version": self.served.version }),
        );
        if let Some(instructions) = self.served.instructions {
            answer.insert("instructions".to_owned(), json!(instructions));
        }
        Value::Object(answer)
    }

    /// The answer of a method of the protocol itself that reads no parameters, or `None` for a
    /// method that an operation answers.
    fn protocol_answer(&self, method: &str) -> Option<Value> {
        match method {
            "initialize" => Some(self.initialize()),
            "ping" => Some(json!({})),
            "contract/id" => Some(json!({ "identity": self.served.identity })),
            "tools/list" => Some(json!({ "tools": self.served.tools(self.allow_changes) })),
            _ => None,
        }
    }

    /// A typed call under `--structured`: the outcome as structured content, with its JSON as
    /// the text.
    fn structured_call(&mut self, name: &str, arguments: Value) -> Result<Value, Fault> {
        self.served
            .call(name, arguments, &self.call, self.allow_changes)
            .map(|outcome| {
                json!({
                    "content": [{ "type": "text", "text": outcome.to_string() }],
                    "structuredContent": outcome,
                    "isError": false,
                })
            })
    }

    /// `tools/call`: the text that the command line prints for the outcome. An ending with no
    /// answer (refused, unavailable or cancelled) is an error result. Under `--structured` the
    /// outcome is structured content instead, with its JSON as the text.
    fn tool_call(&mut self, params: &Value) -> Result<Value, Fault> {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return Err(Fault(INVALID_PARAMS, "tools/call names no tool".to_owned()));
        };
        let arguments = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let spoken = Call { json: false, cancellation: self.call.cancellation.clone() };
        let command = self
            .served
            .speak(name, &arguments, &spoken, self.allow_changes);
        let answered = match command {
            Some(result) => Ok(result),
            None if self.served.structured => self.structured_call(name, arguments),
            None => self
                .served
                .settle(name, arguments, &spoken, self.allow_changes)
                .map(|settled| told(settled.output(), !answers(settled.kind))),
        };
        // A request that the operation cannot read is an error that the caller can correct.
        answered.or_else(|fault| match fault {
            Fault(INVALID_PARAMS, error) => Ok(told(&error, true)),
            other => Err(other),
        })
    }
}

/// One text result of `tools/call`.
fn told(text: &str, is_error: bool) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
}

/// Whether an ending holds an answer, whole or in part.
const fn answers(kind: OutcomeKind) -> bool {
    matches!(kind, OutcomeKind::Answered | OutcomeKind::Incomplete)
}

fn failure(id: &Value, Fault(code, message): &Fault) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// Serves `served` until `input` ends or `signals` is set. Each answer is one line. `call` is
/// the cancellation that each call sees; a signal sets it too.
///
/// # Errors
///
/// When `output` cannot be written, for example into a closed pipe; when the input cannot be read;
/// or when its reader thread cannot start.
fn serve(
    served: &mut Served<'_>,
    allow_changes: bool,
    signals: Cancellation,
    call: Cancellation,
    input: impl BufRead + Send + 'static,
    mut output: impl Write,
) -> std::io::Result<()> {
    let requests = Arc::new(Mutex::new(Requests::default()));
    let lines = read(input, Arc::clone(&requests), call.clone())?;
    let mut session = Session { served, allow_changes, call: Call::served(call), signals, requests };
    while !session.signals.is_cancelled() {
        let answer = match lines.recv_timeout(SIGNAL_CHECK) {
            Err(RecvTimeoutError::Disconnected) => break,
            received => received
                .ok()
                .transpose()?
                .filter(|line| !line.trim().is_empty())
                .and_then(|line| session.line(&line)),
        };
        if let Some(answer) = answer {
            writeln!(output, "{answer}")?;
            output.flush()?;
        }
    }
    Ok(())
}

/// The sentence of help of `serve`.
const ABOUT: &str = "Serve the operations over JSON-RPC and MCP on standard input and output";

/// The command line of `<tool> serve`.
fn serve_command(tool: &str) -> Command {
    Command::new("serve")
        .bin_name(format!("{tool} serve"))
        .about(ABOUT)
        .arg(
            Arg::new(ALLOW_CHANGES)
                .long(ALLOW_CHANGES)
                .action(ArgAction::SetTrue)
                .help("List and answer the operations that change something"),
        )
        .arg(
            Arg::new(STRUCTURED)
                .long(STRUCTURED)
                .action(ArgAction::SetTrue)
                .help("Answer a tool call with the outcome as JSON and structured content, not as text"),
        )
        .arg(
            Arg::new(OPERATIONS)
                .long(OPERATIONS)
                .action(ArgAction::SetTrue)
                .help("List one typed tool for each operation beside the command tool"),
        )
}

/// Runs one call of an executable on the shared facade that also serves. `<tool> serve
/// [--allow-changes]` serves every bound operation over JSON-RPC and MCP, with the admissions of
/// the operations read once from the command line of `serve`; every other command runs as
/// [`Executable::run`] runs it. A definition with a fault serves nothing and ends 4, as every
/// call of it does.
pub fn run(executable: Executable<'_>) -> std::process::ExitCode {
    let words: Vec<OsString> = std::env::args_os().collect();
    if words.get(1).and_then(|word| word.to_str()) != Some("serve") {
        return executable.run();
    }
    let name = match executable.checked(&words) {
        Ok(name) => name,
        Err(ended) => return ended,
    };
    let command = executable.with_admissions(serve_command(&name));
    let version = executable.version_line();
    let contract = executable.contract();
    serve_process(command, &words, |matches| {
        executable
            .served(matches)
            .into_iter()
            .fold(Served::new(&contract, &version), |served, mut operation| {
                let (key, question, properties) = (operation.key, operation.question, operation.properties);
                served.entry(
                    key,
                    question,
                    properties,
                    Box::new(move |call, params| operation.answer(call, params)),
                )
            })
    })
}

/// Runs one call of an executable that also serves. `<tool> serve [--allow-changes]` serves the
/// operations that `served` registers; every other command runs as [`crate::run_answering`]
/// runs it with `tool` and `answers`, so `describe`, the version line, the exit table and a
/// request on standard input hold for it too.
pub fn run_serving<'t, Arguments: Parser>(
    tool: &crate::Tool,
    served: impl FnOnce() -> Served<'t>,
    answers: Vec<crate::Answer<'_>>,
    operation: impl FnOnce(&Call, Arguments) -> Settled,
) -> std::process::ExitCode {
    let words: Vec<OsString> = std::env::args_os().collect();
    if words.get(1).and_then(|word| word.to_str()) != Some("serve") {
        return crate::run_answering(tool, answers, operation);
    }
    let name = Arguments::command().get_name().to_owned();
    serve_process(serve_command(&name), &words, |_| served())
}

/// The process of `<tool> serve`: `command` reads the words after the program name, and `served`
/// builds the operations from what it read. Until the input ends or a signal, it serves them on
/// standard input and output.
fn serve_process<'t>(
    command: Command,
    words: &[OsString],
    served: impl FnOnce(&ArgMatches) -> Served<'t>,
) -> std::process::ExitCode {
    let matches = match command.try_get_matches_from(words.iter().skip(1)) {
        Ok(matches) => matches,
        // Help for `serve` goes to standard output, a malformed `serve` to standard error.
        Err(error) => return crate::clap_ending(&error),
    };
    let signals = Cancellation::default();
    let call = Cancellation::default();
    // As in every call of the host: a signal that cannot be watched leaves the system's own
    // ending.
    signals.watch_signals();
    call.watch_signals();
    let mut served = served(&matches);
    served.structured = matches.get_flag(STRUCTURED);
    served.typed = matches.get_flag(OPERATIONS);
    let ended = serve(
        &mut served,
        matches.get_flag(ALLOW_CHANGES),
        signals,
        call,
        std::io::BufReader::new(std::io::stdin()),
        std::io::stdout().lock(),
    );
    // What the tool holds ends here, its children with it, before the process exits.
    drop(served);
    if let Err(error) = &ended {
        let _ = writeln!(std::io::stderr(), "{error}");
    }
    std::process::ExitCode::from(ended.map_or(ait_core::CLIENT_FAILURE_EXIT, |()| 0))
}

#[cfg(test)]
#[path = "serve_tests.rs"]
mod tests;
