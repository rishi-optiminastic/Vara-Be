//! The ads assistant: read-only tools over the Google and Meta data Varaads
//! has imported, and a model loop that answers questions with them.
//! Every tool is limited to one advertising account, given by the server.

pub mod agent;
pub mod openrouter;
pub mod queries;
pub mod queries_terms;
pub mod range;
pub mod tools;
