//! grust — a Rust port of [gron](https://github.com/tomnomnom/gron):
//! transforms JSON into discrete assignments to make it greppable.

fn main() {
    std::process::exit(grust::cli::run());
}
