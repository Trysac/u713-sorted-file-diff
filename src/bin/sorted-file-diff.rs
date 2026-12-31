use std::io;

use sorted_file_diff::cli;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let code = cli::run(args, io::stdin(), io::stdout(), io::stderr());
    std::process::exit(code);
}
