//! Used only through a re-export of the crate root.
pub fn area(side: u32) -> u32 {
    side * side
}

pub struct Square {
    pub side: u32,
}

impl Square {
    pub fn new(side: u32) -> Self {
        Self { side }
    }

    /// Used by nothing.
    pub fn diagonal(&self) -> u32 {
        self.side * 141 / 100
    }
}
