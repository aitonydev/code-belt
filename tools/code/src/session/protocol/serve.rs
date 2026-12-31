//! The requests that the server asks of the session: workspace settings, and the content of a
//! schema that a file names. Each one is answered within the bound of the exchange.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use lsp_server::{Message, Request, Response};
use lsp_types::request::{Request as Asks, WorkspaceConfiguration};
use lsp_types::{ConfigurationParams, Uri};
use serde_json::Value;

use crate::session::{Budget, NoAnswer, Session};

const INVALID_REQUEST_CODE: i32 = -32600;
const SCHEMA_FILE_LIMIT: u64 = 128 * 1024;

impl Session {
    /// Handles workspace settings and schema-content requests from the server.
    pub(super) fn answer_the_server(
        &mut self,
        asked: Request,
        budget: Budget,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), NoAnswer> {
        if asked.method == "vscode/content" {
            let response = schema_request_uri(asked.params).and_then(|uri| self.schema_content(&uri));
            let message = match response {
                Ok(content) => Message::Response(Response::new_ok(asked.id, content)),
                Err(reason) => Message::Response(Response::new_err(asked.id, INVALID_REQUEST_CODE, reason)),
            };
            return self.send(&message, budget, stop);
        }
        let result = if asked.method == WorkspaceConfiguration::METHOD {
            let items = serde_json::from_value::<ConfigurationParams>(asked.params).map_or(0, |params| params.items.len());
            Value::Array(vec![Value::Null; items])
        } else {
            Value::Null
        };
        let message = Message::Response(Response::new_ok(asked.id, result));
        self.send(&message, budget, stop)
    }

    /// Reads a schema file inside the admitted workspace, within the remaining content bound.
    pub(in crate::session) fn schema_content(&mut self, uri: &str) -> Result<String, String> {
        let uri = Uri::from_str(uri).map_err(|_| "the schema URI is invalid".to_owned())?;
        let path =
            file_uri_path(&uri).ok_or_else(|| "only file schemas inside the admitted workspace may be read".to_owned())?;
        let root = fs::canonicalize(&self.workspace).map_err(|error| error.to_string())?;
        let path = fs::canonicalize(path).map_err(|error| error.to_string())?;
        if !path.starts_with(&root) {
            return Err("the schema is outside the admitted workspace".to_owned());
        }
        let metadata = fs::metadata(&path).map_err(|error| error.to_string())?;
        if !metadata.is_file() || metadata.len() > SCHEMA_FILE_LIMIT || metadata.len() > self.schema_content_remaining {
            return Err("the schema is not a regular file within the content bound".to_owned());
        }
        let mut bytes = Vec::new();
        File::open(path)
            .map_err(|error| error.to_string())?
            .take(SCHEMA_FILE_LIMIT.min(self.schema_content_remaining) + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        let size = u64::try_from(bytes.len()).map_err(|error| error.to_string())?;
        if size > SCHEMA_FILE_LIMIT || size > self.schema_content_remaining {
            return Err("the schema exceeds the remaining content bound".to_owned());
        }
        self.schema_content_remaining -= size;
        String::from_utf8(bytes).map_err(|error| error.to_string())
    }
}

fn schema_request_uri(params: Value) -> Result<String, String> {
    match params {
        Value::String(uri) => Ok(uri),
        Value::Array(values) => match values.as_slice() {
            [Value::String(uri)] => Ok(uri.clone()),
            _ => Err("the schema request must name one URI".to_owned()),
        },
        _ => Err("the schema request must name one URI".to_owned()),
    }
}

/// Decodes an absolute local file URI. Network locations and relative paths are not files.
pub(crate) fn file_uri_path(uri: &Uri) -> Option<PathBuf> {
    let path = uri.as_str().strip_prefix("file://")?;
    let decoded = percent_encoding::percent_decode_str(path)
        .decode_utf8()
        .ok()?;
    let path = Path::new(decoded.as_ref());
    path.is_absolute().then(|| path.to_path_buf())
}
