use std::num::NonZeroUsize;

use clap::Args;

use super::cli::*;
use super::protocol::*;
use super::support::*;
use crate::executable::{CliAdapter, Executable, Unadmitted};

/// An option of a tool may not take the host's name `form`.
#[derive(Args)]
pub(super) struct FormOptions {
    /// A form of the tool's own.
    #[arg(long)]
    form: String,
}

struct FormCli;

impl CliAdapter for FormCli {
    type Request = Headers;
    type Options = FormOptions;
    type Admission = Nothing;
    type Context = ();

    fn request(options: FormOptions) -> Result<Headers, clap::Error> {
        Ok(Headers { member: options.form })
    }

    fn admit(_: Nothing) -> Result<(), Unadmitted<String>> {
        Ok(())
    }
}

#[test]
fn an_option_named_form_is_the_hosts_own() {
    let faulty = Executable::new(protocol_contract, build())
        .about("Declares the host's option")
        .request_limit(NonZeroUsize::new(LIMIT).unwrap())
        .bind::<FormCli>(headers);
    assert_eq!(
        faulty.faults(),
        ["proto headers: the option form is the host's own"]
    );
}
