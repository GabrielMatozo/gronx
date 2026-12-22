//! gronx — a Rust port of [gron](https://github.com/tomnomnom/gron):
//! transforms JSON into discrete assignments to make it greppable.

#![forbid(unsafe_code)]

fn main() {
    std::process::exit(gronx::cli::run());
}
