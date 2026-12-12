//! Private W8 codec. Parsing establishes shape, not caller identity or execution authority.
mod catalog;
mod codec;
mod dto;
mod scalar;

pub(crate) use catalog::Catalog;
pub(crate) use codec::*;
pub(crate) use dto::*;
pub(crate) use scalar::*;

#[cfg(test)]
mod tests;
