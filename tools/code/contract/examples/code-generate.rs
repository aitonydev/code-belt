//! Writes this contract's generated schema and operation list.
use code_contract::generated;

fn main() -> std::io::Result<()> {
    ait_test::write_generated(&ait_test::generated_folder(), &generated::builder())
}
