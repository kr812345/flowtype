mod logic;

fn main() {
    #[cfg(windows)]
    {
        if let Err(error) = win::run() {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
    #[cfg(not(windows))]
    {
        eprintln!("Flowtype inserts text into Windows apps. Cross-compile the release binary with cargo xwin build --release --target x86_64-pc-windows-msvc -p flowtype-desktop");
        std::process::exit(1);
    }
}

#[cfg(windows)]
mod win;
