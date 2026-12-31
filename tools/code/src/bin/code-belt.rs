//! The command line of `code-belt`: it runs the library's command line with the arguments of this process.

use std::process::ExitCode;

fn main() -> ExitCode {
    code_internal::run()
}
