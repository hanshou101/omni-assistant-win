#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CliCommand {
    pub context_files: Vec<String>,
    pub action_id: Option<String>,
    pub open_panel: bool,
    /// Run full foreground selection / desktop-file capture pipeline and open the Super Panel.
    /// Designed for external single-authority triggers (e.g. AutoHotkey / mouse gesture tools)
    /// to avoid dual WH_MOUSE_LL hook conflicts.
    pub trigger_panel: bool,
    /// Optional path to a previous executable renamed to `.old` during self-update; deleted cleanly
    /// shortly after startup so zero stale update binaries linger.
    pub cleanup_old_exe: Option<String>,
    pub install_context_menu: bool,
    pub uninstall_context_menu: bool,
}

impl CliCommand {
    /// Parse argv (skipping argv[0] executable path).
    pub fn parse_args<I, S>(args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut cmd = Self::default();
        let items: Vec<String> = args.into_iter().map(|s| s.as_ref().to_string()).collect();
        let mut i = 0;
        while i < items.len() {
            match items[i].as_str() {
                "--context-file" => {
                    if let Some(val) = items.get(i + 1) {
                        if !val.trim().is_empty() {
                            cmd.context_files.push(val.clone());
                        }
                        i += 2;
                        continue;
                    }
                }
                "--action" => {
                    if let Some(val) = items.get(i + 1) {
                        if !val.trim().is_empty() {
                            cmd.action_id = Some(val.clone());
                        }
                        i += 2;
                        continue;
                    }
                }
                "--open-panel" => {
                    cmd.open_panel = true;
                }
                "--trigger-panel" => {
                    cmd.trigger_panel = true;
                }
                "--cleanup-old" => {
                    if let Some(val) = items.get(i + 1) {
                        if !val.trim().is_empty() {
                            cmd.cleanup_old_exe = Some(val.clone());
                        }
                        i += 2;
                        continue;
                    }
                }
                "--install-context-menu" => {
                    cmd.install_context_menu = true;
                }
                "--uninstall-context-menu" => {
                    cmd.uninstall_context_menu = true;
                }
                other if !other.starts_with('-') && !other.trim().is_empty() => {
                    cmd.context_files.push(other.to_string());
                }
                _ => {}
            }
            i += 1;
        }
        cmd
    }

    pub fn has_invocation(&self) -> bool {
        !self.context_files.is_empty()
            || self.action_id.is_some()
            || self.open_panel
            || self.trigger_panel
            || self.install_context_menu
            || self.uninstall_context_menu
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shell_context_menu_flags_and_bare_paths() {
        let cmd = CliCommand::parse_args([
            "--action",
            "win-copy-path",
            "--context-file",
            r"C:\Users\demo\file.txt",
        ]);
        assert_eq!(cmd.action_id.as_deref(), Some("win-copy-path"));
        assert_eq!(cmd.context_files, vec![r"C:\Users\demo\file.txt"]);
        assert!(cmd.has_invocation());

        let bare = CliCommand::parse_args([r"D:\Docs\report.pdf"]);
        assert_eq!(bare.context_files, vec![r"D:\Docs\report.pdf"]);
        assert!(bare.action_id.is_none());

        let trig = CliCommand::parse_args(["--trigger-panel"]);
        assert!(trig.trigger_panel);
        assert!(trig.has_invocation());
    }
}
