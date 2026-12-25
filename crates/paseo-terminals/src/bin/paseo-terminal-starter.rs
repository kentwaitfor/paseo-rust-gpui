//! Only for the tests of this crate. The daemon is its own starter.

fn main() -> std::process::ExitCode {
    paseo_terminals::become_program(std::env::args_os().skip(1))
}
