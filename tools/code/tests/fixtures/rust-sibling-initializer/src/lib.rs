//! A function beside two sibling initializers. `run` calls `step_one` and `step_two`, and
//! `step_two` calls `leaf`. The constant `LIMIT` calls `limit` and the static `SEED` calls `seed`:
//! those calls belong to the initializers, and no call of `run` or `step_two`.

const fn limit() -> u32 {
    10
}

const LIMIT: u32 = limit();

pub fn step_one(value: u32) -> u32 {
    value + 1
}

pub fn leaf(value: u32) -> u32 {
    value * 2
}

pub fn step_two(value: u32) -> u32 {
    leaf(value)
}

pub fn run(value: u32) -> u32 {
    step_two(step_one(value))
}

const fn seed() -> u32 {
    3
}

static SEED: u32 = seed();
