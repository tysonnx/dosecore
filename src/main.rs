// small demo: runs the sample protocol and prints a report.
//
//   cargo run                  report for right now
//   cargo run -- --now 1767225600
//   cargo run -- --log         print the sample log instead

use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // the cli is the one place allowed to read the clock
    let mut now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let mut print_log = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--now" => {
                i += 1;
                match args.get(i).and_then(|s| s.parse().ok()) {
                    Some(t) => now = t,
                    None => {
                        eprintln!("--now needs unix seconds");
                        std::process::exit(2);
                    }
                }
            }
            "--log" => print_log = true,
            "-h" | "--help" => {
                println!("usage: dosecore-demo [--now UNIX_SECS] [--log]");
                return;
            }
            other => {
                eprintln!("unknown argument {other:?}, try --help");
                std::process::exit(2);
            }
        }
        i += 1;
    }
    if print_log {
        print!("{}", dosecore::demo::sample_log(now));
    } else {
        print!("{}", dosecore::demo::report(now));
    }
}
