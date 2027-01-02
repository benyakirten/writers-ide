//! Host-owned native plugin services. Wire validation alone never authorizes a call.
mod activation;
#[cfg(test)]
mod coordinator;
#[cfg(test)]
mod fixture;
mod requests;
mod wire;
