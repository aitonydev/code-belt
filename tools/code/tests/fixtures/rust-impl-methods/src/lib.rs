pub struct Stamp(pub i64);

impl Stamp {
    pub fn later(&self, days: i64) -> i64 {
        self.0 + days
    }
}

impl std::fmt::Display for Stamp {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

pub trait Digest {
    fn digest(&self) -> u8;
}

impl Digest for [u8] {
    fn digest(&self) -> u8 {
        self.len() as u8
    }
}

pub mod wrap {
    pub struct Wrapper<T>(pub T);

    impl<T: Copy> Wrapper<T> {
        pub fn get(&self) -> T {
            self.0
        }
    }
}
