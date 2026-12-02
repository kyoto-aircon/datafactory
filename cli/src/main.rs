fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match datafactory_cli::run_command(&args) {
        Ok(out) => println!("{out}"),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
