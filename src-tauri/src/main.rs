fn main() {
    // `otakubox --session-host`: the per-launch helper that hosts a game's processes.
    if std::env::args_os().nth(1).is_some_and(|a| a == otakubox_lib::launch::host::ARG) {
        std::process::exit(otakubox_lib::launch::host::run());
    }
    otakubox_lib::run()
}
