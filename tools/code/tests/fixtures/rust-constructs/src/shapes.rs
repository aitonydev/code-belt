//! A trait with two implementations whose types are named differently, and the free function.
pub fn area(side: u32) -> u32 {
    side * side
}

pub trait Named {
    fn name(&self) -> String;
}

pub struct Square {
    pub side: u32,
}

pub struct Circle {
    pub radius: u32,
}

impl Square {
    pub fn new(side: u32) -> Self {
        Self { side }
    }

    pub fn diagonal(&self) -> u32 {
        self.side * 141 / 100
    }
}

impl Named for Square {
    fn name(&self) -> String {
        "square".to_owned()
    }
}

impl Named for Circle {
    fn name(&self) -> String {
        "circle".to_owned()
    }
}
