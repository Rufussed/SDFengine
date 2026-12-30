//! Stands in for `chip.rs` in builds without the `gpu` feature. There is no way to make one of these, so
//! none of it ever runs.

use super::State;
use glam::UVec3;

#[derive(Clone)]
pub enum Chip {}

pub enum Tank {}

impl Tank {
    pub fn new(chip: &Chip, _: UVec3, _: &[f32], _: [usize; 3]) -> Self {
        match *chip {}
    }
    pub fn state(&mut self) -> State {
        match *self {}
    }
    pub fn flying(&self) -> usize {
        match *self {}
    }
    pub fn landed(&self) -> bool {
        match *self {}
    }
    pub fn patch(&self, _: usize, _: &[u32]) {
        match *self {}
    }
    pub fn step(&mut self, _: &[u32], _: &[u32], _: &[f32], _: usize) {
        match *self {}
    }
    pub fn take(&mut self, _: &mut [u32]) {
        match *self {}
    }
}
