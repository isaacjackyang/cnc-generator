//! cnc-gen: generator for CNC axes. They are single axes, which are linear actuators, tables with two of them, and
//! machines with three.

pub mod brep;
pub mod agent;
pub mod asm;
pub mod book;
pub mod bspline;
pub mod calc;
pub mod capacity;
pub mod failure;
pub mod catalog;
pub mod clash;
mod cover;
pub mod cli;
pub mod dxf;
pub mod export;
pub mod geom;
pub mod gui;
pub mod layout;
pub mod machine;
pub mod mesh;
pub mod model;
pub mod motors;
pub mod office;
pub mod params;
pub mod parts;
pub mod render;
pub mod solids;
pub mod step;
pub mod table;
pub mod tablecalc;
pub mod xyz;
pub mod xyzcalc;
