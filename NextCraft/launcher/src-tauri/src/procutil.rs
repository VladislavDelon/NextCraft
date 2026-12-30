use std::process::Command;

/// Hides the console window for child processes on Windows. No-op elsewhere.
///
/// GUI-subsystem apps (the release launcher) spawn console-subsystem children
/// (java.exe, powershell, cmd, taskkill) with a visible console window unless
/// CREATE_NO_WINDOW is passed. All launcher spawns go through this helper so
/// no terminals pop up while gaming.
pub fn no_window(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}
