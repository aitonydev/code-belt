// `Locked` is not declared in `keys`: it is a name that the glob import of `keys` brings in.
pub fn locked() -> super::Locked {
    super::Locked(1)
}
